package mhc.privatecloud.logic

import mhc.privatecloud.api.apis.DefaultApi
import mhc.privatecloud.api.models.ErrorCode
import java.net.HttpURLConnection.HTTP_UNAUTHORIZED
import java.time.OffsetDateTime

/** A device on which the User has a Session. `name` is `null` if the device gave none; `isCurrent`: this device. */
data class Device(val id: String, val name: String?, val lastUsedAt: OffsetDateTime, val isCurrent: Boolean)

/** Who is signed in, and on which devices. */
data class Overview(val userName: String, val devices: List<Device>)

/** Result of a request with the Session of this device. */
sealed interface AccountResult<out T> {
    data class Ok<T>(val value: T) : AccountResult<T>

    /** The Session is no longer valid; the token is forgotten. */
    data object SessionEnded : AccountResult<Nothing>

    /** The request did not work; the Session stays. */
    data class Failed(val failure: Failure) : AccountResult<Nothing>
}

/** Everything the App does with the Session of this device. If the Core answers 401, the token is forgotten. */
class Account(private val core: CoreConnection, private val sessions: SessionStore) {
    /** Loads the User and the devices, and thereby checks the Session. */
    suspend fun overview(): AccountResult<Overview> = when (val user = request { it.getMe() }) {
        is AccountResult.Ok -> request { api ->
            Overview(
                userName = user.value.name,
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

    /** Signs out this device: the Core ends the Session, then the App forgets the token. */
    suspend fun signOut(): AccountResult<Unit> =
        request { it.signOut() }.also { if (it is AccountResult.Ok) sessions.clear() }

    private suspend fun <T> request(call: (DefaultApi) -> T): AccountResult<T> {
        val token = sessions.read() ?: return AccountResult.SessionEnded
        return when (val answer = core.request(token, call)) {
            is CoreAnswer.Ok -> AccountResult.Ok(answer.value)
            is CoreAnswer.Failed -> if (answer.status == HTTP_UNAUTHORIZED) {
                sessions.clear()
                AccountResult.SessionEnded
            } else {
                AccountResult.Failed(answer.failure)
            }
        }
    }
}
