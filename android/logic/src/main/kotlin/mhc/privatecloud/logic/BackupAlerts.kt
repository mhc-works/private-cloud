package mhc.privatecloud.logic

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import mhc.privatecloud.api.models.Backup
import mhc.privatecloud.api.models.BackupError
import mhc.privatecloud.api.models.BackupInterval
import mhc.privatecloud.api.models.BackupTargetStatus
import mhc.privatecloud.api.models.ErrorCode
import java.time.Duration
import java.time.Instant

/** Port to the device: what the messages about the Backup remember. Never a secret. */
interface AlertStore {
    fun read(): String?

    /** `null` deletes it. */
    fun write(text: String?)
}

enum class AlertKind { BACKUP_TOO_OLD, BACKUP_FAILED, TRIAL_FAILED }

enum class BackupTarget { DISK, PROVIDER }

/** One disturbance of the Backup. [target] is `null` for the age. */
data class BackupAlert(val kind: AlertKind, val target: BackupTarget? = null)

/** Port to the messages of the device. */
interface AlertNotifier {
    /** `false` if the device does not let it show. */
    fun show(alert: BackupAlert): Boolean

    fun withdrawAll()
}

/** Whatever belongs to a Session goes with it: the messages, and what they know. */
class AlertSessionStore(
    private val sessions: SessionStore,
    private val alerts: AlertStore,
    private val notifier: AlertNotifier,
) : SessionStore {
    override fun read() = sessions.read()

    override fun write(token: String) {
        forget()
        sessions.write(token)
    }

    override fun clear() {
        forget()
        sessions.clear()
    }

    private fun forget() {
        alerts.write(null)
        notifier.withdrawAll()
    }
}

/**
 * The messages to the Admin about the Backup (#32). The device checks from time to time. Without an answer of the Core it
 * decides from what it saw last, so a Pi that is off is noticed too. One disturbance is reported once: again only after it
 * was solved and returns, or if it fails in another way.
 */
class BackupAlerts(
    private val sessions: SessionStore,
    private val store: AlertStore,
    private val notifier: AlertNotifier,
    private val clock: () -> Instant = Instant::now,
) {
    private val oneAtATime = Mutex()

    /** Asks the Core, and reports what is new. */
    suspend fun check(core: CoreConnection) {
        val token = sessions.read() ?: return store.write(null)
        if (oneAtATime.withLock { remembered(token)?.isAdmin == false }) return
        when (val result = core.requestWithSession(token, sessions) { it.getBackup() }) {
            is AccountResult.Ok -> remember(token, result.value)
            AccountResult.SessionEnded -> return
            is AccountResult.Failed -> if (result.failure == Failure.Rejected(ErrorCode.ADMIN_ONLY)) {
                return oneAtATime.withLock { write(token, Memory(fingerprint(token), isAdmin = false)) }
            }
        }
        report(token)
    }

    /** What the page "Backup" has just loaded. It reports nothing: the Admin sees it. */
    suspend fun remember(backup: Backup) {
        remember(sessions.read() ?: return, backup)
    }

    private suspend fun remember(token: String, backup: Backup) = oneAtATime.withLock {
        val earlier = remembered(token)
        val session = fingerprint(token)
        // Off means no message, and what was reported counts no more.
        if (!backup.settings.enabled) return@withLock write(token, Memory(session))
        val targets = listOfNotNull(
            backup.disk.takeIf { backup.settings.diskEnabled }?.let { BackupTarget.DISK to it },
            backup.s3.takeIf { backup.settings.s3Enabled }?.let { BackupTarget.PROVIDER to it },
        ).map { (target, status) -> status.memory(target, backup.isRunning, earlier?.targets?.find { it.target == target }) }
        // Without a success: the last one that this device saw, or else when it saw the Backup switched on first.
        val ageFrom = targets.mapNotNull { it.lastSuccessAt }.maxOrNull()
            ?: earlier?.takeIf { it.isEnabled }?.ageFrom
            ?: clock().epochSecond
        val memory = Memory(
            session = session,
            isEnabled = true,
            interval = backup.settings.interval,
            targets = targets,
            ageFrom = ageFrom,
        )
        // What is solved can be reported again.
        val unsolved = memory.disturbances().map { (alert) -> alert.key }
        val reported = earlier?.reported.orEmpty().filter { key -> unsolved.any(key::startsWith) }.toSet()
        write(token, memory.copy(reported = reported))
    }

    private fun BackupTargetStatus.memory(target: BackupTarget, isRunning: Boolean, earlier: TargetMemory?) = TargetMemory(
        target = target,
        lastSuccessAt = lastSuccessAt?.toEpochSecond(),
        error = error,
        // While a trial restore goes on, the Core calls it interrupted, in case the Pi loses its power.
        trialError = if (isRunning && trialError == BackupError.INTERRUPTED) earlier?.trialError else trialError,
    )

    private suspend fun report(token: String) = oneAtATime.withLock {
        val memory = remembered(token)
        if (sessions.read() != token || memory == null || !memory.isEnabled) return@withLock
        var reported = memory.reported
        for ((alert, cause) in memory.disturbances()) {
            val key = alert.key + cause
            if (key !in reported && notifier.show(alert)) reported = reported + key
        }
        write(token, memory.copy(reported = reported))
    }

    /** Each disturbance with the way in which it fails. */
    private fun Memory.disturbances(): List<Pair<BackupAlert, String>> = buildList {
        val age = Duration.between(Instant.ofEpochSecond(ageFrom), clock())
        if (interval != null && age > maxOf(interval.duration.multipliedBy(INTERVALS_UNTIL_TOO_OLD), MINIMUM_AGE)) {
            add(BackupAlert(AlertKind.BACKUP_TOO_OLD) to "")
        }
        for (target in targets) {
            target.error?.let { add(BackupAlert(AlertKind.BACKUP_FAILED, target.target) to it.value) }
            target.trialError?.let { add(BackupAlert(AlertKind.TRIAL_FAILED, target.target) to it.value) }
        }
    }

    private val BackupAlert.key get() = "$kind/$target/"

    private val BackupInterval.duration: Duration
        get() = when (this) {
            BackupInterval.EVERY_6_HOURS -> Duration.ofHours(6)
            BackupInterval.EVERY_12_HOURS -> Duration.ofHours(12)
            BackupInterval.DAILY -> Duration.ofDays(1)
            BackupInterval.WEEKLY -> Duration.ofDays(7)
        }

    /** `null` if there is nothing about this Session. */
    private fun remembered(token: String): Memory? = try {
        store.read()?.let { Json.decodeFromString<Memory>(it) }?.takeIf { it.session == fingerprint(token) }
    } catch (e: IllegalArgumentException) { // written by another version of the App
        null
    }

    private fun write(token: String, memory: Memory) {
        if (sessions.read() == token) store.write(Json.encodeToString(memory))
    }

    /** What the decision needs, and nothing else. */
    @Serializable
    private data class Memory(
        /** A fingerprint of the token, so that another Session starts without a memory. */
        val session: String,
        val isAdmin: Boolean = true,
        val isEnabled: Boolean = false,
        val interval: BackupInterval? = null,
        /** Only the targets that are on. */
        val targets: List<TargetMemory> = emptyList(),
        /** Seconds since 1970, from which the age of the Backup counts. */
        val ageFrom: Long = 0,
        val reported: Set<String> = emptySet(),
    )

    @Serializable
    private data class TargetMemory(
        val target: BackupTarget,
        val lastSuccessAt: Long?,
        val error: BackupError?,
        val trialError: BackupError?,
    )

    private companion object {
        const val INTERVALS_UNTIL_TOO_OLD = 2L
        val MINIMUM_AGE: Duration = Duration.ofDays(2)
    }
}
