package mhc.privatecloud.logic

import kotlinx.coroutines.CancellationException
import mhc.privatecloud.api.apis.DefaultApi
import mhc.privatecloud.api.models.ErrorCode
import mhc.privatecloud.api.models.UserRole
import java.net.HttpURLConnection.HTTP_UNAUTHORIZED
import java.time.OffsetDateTime

/** A device on which the User has a Session. `name` is `null` if the device gave none; `isCurrent`: this device. */
data class Device(val id: String, val name: String?, val lastUsedAt: OffsetDateTime, val isCurrent: Boolean)

/** Who is signed in, and on which devices. `isAdmin` only shows the page "Backup"; the Core checks the role again. */
data class Overview(val userName: String, val isAdmin: Boolean, val devices: List<Device>)

/** Result of a request with the Session of this device. */
sealed interface AccountResult<out T> {
    data class Ok<T>(val value: T) : AccountResult<T>

    /** The Session is no longer valid; the token is forgotten. */
    data object SessionEnded : AccountResult<Nothing>

    /** The request did not work; the Session stays. */
    data class Failed(val failure: Failure) : AccountResult<Nothing>
}

/** Everything the App does with the Session of this device. If the Core answers 401, the token is forgotten. */
class Account(private val core: CoreConnection, private val sessions: SessionStore, private val items: LocalItems) {
    /** Loads the User and the devices, and thereby checks the Session. */
    suspend fun overview(): AccountResult<Overview> = when (val user = request { it.getMe() }) {
        is AccountResult.Ok -> request { api ->
            Overview(
                userName = user.value.name,
                isAdmin = user.value.role == UserRole.ADMIN,
                devices = api.listSessions().map { Device(it.id, it.deviceName, it.lastUsedAt, it.isCurrent) },
            )
        }
        is AccountResult.Failed -> user
        AccountResult.SessionEnded -> AccountResult.SessionEnded
    }

    /** Signs out a device. If it is already signed out, the goal is reached. */
    suspend fun signOutDevice(id: String): AccountResult<Unit> {
        val result = request { it.endSession(id) }
        return if (result == AccountResult.Failed(Failure.Rejected(ErrorCode.UNKNOWN_SESSION))) AccountResult.Ok(Unit) else result
    }

    /**
     * Signs out this device: the Core ends the Session, then the App forgets the token and deletes the Items of the User,
     * also those that wait for the Sync. Without an answer of the Core everything stays.
     */
    suspend fun signOut(): AccountResult<Unit> {
        val token = sessions.read() ?: return AccountResult.SessionEnded
        val result = request { it.signOut() }
        if (result is AccountResult.Failed) return result
        return try {
            items.deleteAllOf(fingerprint(token))
            result
        } catch (e: CancellationException) {
            throw e
        } catch (e: RuntimeException) { // see Sync.run; without their Session nobody sees the Items, and another User deletes them
            AccountResult.Failed(Failure.StorageFailed)
        } finally {
            if (sessions.read() == token) sessions.clear() // the User can have a new Session meanwhile
        }
    }

    private suspend fun <T> request(call: (DefaultApi) -> T): AccountResult<T> = core.requestWithSession(sessions, call)
}

internal suspend fun <T> CoreConnection.requestWithSession(sessions: SessionStore, call: (DefaultApi) -> T): AccountResult<T> {
    val token = sessions.read() ?: return AccountResult.SessionEnded
    return requestWithSession(token, sessions, call)
}

/**
 * Calls the Core with a Session. If the Core answers 401, the token is forgotten, unless a new Session replaced it
 * meanwhile. The Items stay: a Core restored from a backup knows neither the Session nor the latest changes, and gets them
 * after the next sign-in.
 */
internal suspend fun <T> CoreConnection.requestWithSession(
    token: String,
    sessions: SessionStore,
    call: (DefaultApi) -> T,
): AccountResult<T> = when (val answer = request(token, call)) {
    is CoreAnswer.Ok -> AccountResult.Ok(answer.value)
    is CoreAnswer.Failed -> if (answer.status == HTTP_UNAUTHORIZED) {
        if (sessions.read() == token) sessions.clear()
        AccountResult.SessionEnded
    } else {
        AccountResult.Failed(answer.failure)
    }
}
