package mhc.privatecloud.logic

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import mhc.privatecloud.api.apis.DefaultApi
import mhc.privatecloud.api.models.ErrorCode
import mhc.privatecloud.api.models.PushRequest
import mhc.privatecloud.api.models.Rejection
import java.security.MessageDigest
import java.util.HexFormat

sealed interface SyncResult {
    /** Core and device have the same state, apart from changes made since then. */
    data object Done : SyncResult

    /** What the Core does not have yet stays in the queue. */
    data class Failed(val failure: Failure) : SyncResult

    /**
     * The device still has [count] Items of another User that the Core may lack. The current User has to decide.
     * [successor] is the current User if they may take over the Items ([LocalItems.takeOver]).
     */
    data class OtherUser(val count: Int, val successor: LocalOwner?) : SyncResult

    /** Nobody is signed in any more. */
    data object NoSession : SyncResult

    /** Whether the same Sync can succeed later without the User. */
    val isWorthRepeating get() = this is Failed && failure != Failure.ChangeRejected
}

/** `result` is that of the last Sync, or `null` before the first. `hasNetwork` is what the device says, for the open App. */
data class SyncStatus(val isRunning: Boolean = false, val result: SyncResult? = null, val hasNetwork: Boolean = true) {
    /** The state in one word. A running Sync does not change it, so that it does not flicker each time the App opens. */
    fun summary(waitingCount: Int): SyncSummary {
        val summary = resultSummary(waitingCount)
        return if (hasNetwork || summary == SyncSummary.PROBLEM) summary else SyncSummary.OFFLINE
    }

    private fun resultSummary(waitingCount: Int): SyncSummary = when (result) {
        is SyncResult.Failed -> when {
            result.failure is Failure.Unreachable || result.failure is Failure.TimedOut -> SyncSummary.OFFLINE
            result.failure.isTemporary -> SyncSummary.WAITING
            else -> SyncSummary.PROBLEM
        }
        SyncResult.Done -> if (waitingCount == 0) SyncSummary.DONE else SyncSummary.WAITING
        is SyncResult.OtherUser, SyncResult.NoSession, null -> SyncSummary.WAITING
    }

    /** For example while the Core restarts behind its proxy. */
    private val Failure.isTemporary
        get() = this == Failure.TooManyRequests || this == Failure.Rejected(ErrorCode.UNAVAILABLE) ||
            (this is Failure.HttpError && status >= HTTP_SERVER_ERROR)

    private companion object {
        const val HTTP_SERVER_ERROR = 500
    }
}

enum class SyncSummary {
    /** Core and device have the same state. */
    DONE,

    /** The next Sync probably brings Core and device to the same state. */
    WAITING,

    /** The App works without the Core and syncs by itself when it is back. */
    OFFLINE,

    /** Without the User it does not get better, or only by chance. */
    PROBLEM,
}

/** Exchanges the Items of this device with the Core (ADR 0002). There is one for the whole App. */
class Sync(
    private val items: LocalItems,
    private val addresses: AddressStore,
    private val sessions: SessionStore,
    private val connect: (CoreAddress) -> CoreConnection = ::CoreConnection,
) {
    private val oneAtATime = Mutex()
    private val requests = Channel<Unit>(Channel.CONFLATED)
    private val mutableStatus = MutableStateFlow(SyncStatus())
    val status: StateFlow<SyncStatus> = mutableStatus.asStateFlow()

    /** The device lost its last network or has one again. */
    fun networkChanged(isAvailable: Boolean) = mutableStatus.update { it.copy(hasNetwork = isAvailable) }

    /** Asks for a Sync. Several requests shortly after each other start one. */
    fun request() {
        requests.trySend(Unit)
    }

    /** Runs the requested Syncs one after the other and never returns. */
    suspend fun runRequests() {
        for (request in requests) {
            delay(COLLECTING_MILLISECONDS)
            requests.tryReceive()
            run()
        }
    }

    /** For the closed App: a Sync if changes wait. Returns whether trying again later can still help them. */
    suspend fun runForWaiting(): Boolean {
        if (items.waitingCount.first() == 0) return false
        return run().isWorthRepeating
    }

    suspend fun run(): SyncResult = oneAtATime.withLock {
        mutableStatus.update { it.copy(isRunning = true) }
        val result = try {
            exchange()
        } catch (e: CancellationException) {
            mutableStatus.update { it.copy(isRunning = false) }
            throw e
        } catch (e: RuntimeException) { // for example, the storage is full; SQLite has another exception on the JVM than on Android
            SyncResult.Failed(Failure.StorageFailed)
        }
        // After a success there is a network, also if the device has not reported it yet.
        mutableStatus.update { SyncStatus(result = result, hasNetwork = it.hasNetwork || result == SyncResult.Done) }
        result
    }

    private suspend fun exchange(): SyncResult {
        val address = addresses.read() ?: return SyncResult.NoSession
        val token = sessions.read() ?: return SyncResult.NoSession
        val session = fingerprint(token)
        val core = connect(address)
        if (items.owner(session)?.userName == null) {
            val user = ask(core, token) { it.getMe() }.valueOr { return it }
            val dataState = if (items.belongToOtherUser(address, user.id)) {
                ask(core, token) { it.listChanges(0) }.valueOr { return it }.dataState.toString()
            } else {
                null
            }
            items.claim(LocalOwner(address.text, user.id, session, userName = user.name), dataState)?.let { return it }
        }

        var hasReloaded = false
        while (true) {
            val rejections = push(core, token, session).valueOr { return it }
            val owner = items.owner(session) ?: return SyncResult.NoSession
            val since = owner.lastChange
            val page = ask(core, token) { it.listChanges(since) }.valueOr { return it }
            val dataState = page.dataState.toString()
            // New changes can catch up with `since` after a restore of the Core. Only the other state shows it then.
            val isOtherState = owner.dataState != null && owner.dataState != dataState
            if (page.reloadRequired || isOtherState || Rejection.UNKNOWN_PARENT in rejections) {
                if (hasReloaded) return SyncResult.Failed(Failure.UnexpectedAnswer(address.text))
                hasReloaded = true
                items.reload(session, dataState) ?: return SyncResult.NoSession
                continue
            }
            // Without progress the Core would be asked forever.
            if (page.hasMore && page.lastChange <= since) return SyncResult.Failed(Failure.UnexpectedAnswer(address.text))
            items.store(session, page) ?: return SyncResult.NoSession
            if (page.hasMore) continue
            return if (rejections.isEmpty()) SyncResult.Done else SyncResult.Failed(Failure.ChangeRejected)
        }
    }

    /** Sends the whole queue once, in several requests if necessary. */
    private suspend fun push(core: CoreConnection, token: String, session: String): Answer<Set<Rejection?>> {
        val rejections = mutableSetOf<Rejection?>()
        var lastNumber = 0L
        while (true) {
            val batch = items.startSending(session, after = lastNumber) ?: return Answer.Stop(SyncResult.NoSession)
            if (batch.revisions.isEmpty()) return Answer.Value(rejections)
            val response = ask(core, token) { it.pushRevisions(PushRequest(batch.revisions)) }.valueOr { return Answer.Stop(it) }
            rejections += items.finishSending(session, response.results) ?: return Answer.Stop(SyncResult.NoSession)
            lastNumber = batch.lastNumber
        }
    }

    private sealed interface Answer<out T> {
        data class Value<T>(val value: T) : Answer<T>
        data class Stop(val result: SyncResult) : Answer<Nothing>
    }

    private inline fun <T> Answer<T>.valueOr(stop: (SyncResult) -> Nothing): T = when (this) {
        is Answer.Value -> value
        is Answer.Stop -> stop(result)
    }

    private suspend fun <T> ask(core: CoreConnection, token: String, call: (DefaultApi) -> T): Answer<T> =
        when (val result = core.requestWithSession(token, sessions, call)) {
            is AccountResult.Ok -> Answer.Value(result.value)
            is AccountResult.Failed -> Answer.Stop(SyncResult.Failed(result.failure))
            AccountResult.SessionEnded -> Answer.Stop(SyncResult.NoSession)
        }

    private companion object {
        /** Collects quick taps into one Sync: nginx in front of the Core takes only 10 requests per second. */
        const val COLLECTING_MILLISECONDS = 500L
    }
}

/** Names a Session without revealing its token. The token is random, so a hash is enough. */
internal fun fingerprint(token: String): String =
    HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(token.toByteArray()))
