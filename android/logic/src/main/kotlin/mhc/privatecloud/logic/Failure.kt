package mhc.privatecloud.logic

import mhc.privatecloud.api.models.ErrorCode

/** What a passkey is used for. Some failures need other advice for each purpose. */
enum class PasskeyPurpose { SETUP, SIGN_IN, RECOVERY }

/** Why the device gave no passkey. */
enum class PasskeyProblem {
    /** No password manager for passkeys is set up. */
    NO_PROVIDER,

    /** The device has no passkey for this Core. */
    NO_PASSKEY,

    /** Usually the domain of the Core does not name this App in its asset links. */
    APP_NOT_LINKED,
    INTERRUPTED,
    OTHER,
}

/**
 * Why something did not work. The logic only says what happened; the user interface chooses the text.
 * A failure never contains a code, a token, an answer of the passkey or the text of an exception.
 */
sealed interface Failure {
    /** The Core rejected the request with a code of the contract. */
    data class Rejected(val code: ErrorCode) : Failure

    /** The Core rejected the request with a code that this version of the App does not know. */
    data class UnknownErrorCode(val status: Int) : Failure

    /** An HTTP error without a code of the Core, for example from the proxy. */
    data class HttpError(val address: String, val status: Int) : Failure
    data object TooManyRequests : Failure
    data class Unreachable(val address: String) : Failure
    data class TimedOut(val address: String) : Failure

    /** Something answered, but not as the contract says. */
    data class UnexpectedAnswer(val address: String) : Failure

    /** The Core at this address asks for a passkey of another domain. It could pass the answer on and take over the Session. */
    data class ForeignPasskeyDomain(val address: String) : Failure

    /** The proxy hides this operation outside the home network. */
    data class HomeNetworkOnly(val purpose: PasskeyPurpose) : Failure

    data object NameMissing : Failure
    data class NameTooLong(val maximumLength: Int) : Failure
    data object CodeMissing : Failure

    data class Device(val problem: PasskeyProblem) : Failure

    /** The completion got no usable answer, so the Core may have completed the operation. */
    data class CompletionUnanswered(val purpose: PasskeyPurpose, val cause: Failure) : Failure

    /** The Core completed the operation, but the keystore of the device did not store the Session. */
    data class SessionNotStored(val purpose: PasskeyPurpose) : Failure

    /** The device has no screen lock, so it cannot check who holds it. */
    data object ScreenLockMissing : Failure

    /** The device could not ask for biometrics or the screen lock, for example after too many attempts. */
    data object PresenceNotChecked : Failure

    /** Another device changed the settings of the Backup after this one loaded them. */
    data object BackupChangedMeanwhile : Failure

    /** The Backup would be on without a target. */
    data object BackupTargetMissing : Failure

    /** The Admin confirmed the password of the Backup too late, another one replaced it, or an answer of the Core was lost. */
    data object BackupPasswordExpired : Failure

    /** The disk that the Admin chose is not in the list of the Core any more. */
    data object BackupDiskGone : Failure

    /** The Core cannot plan the Backup in the time zone of this device. */
    data class UnknownTimeZone(val timeZone: String) : Failure

    /** Signed out, ended on another device, or expired. */
    data object SessionEnded : Failure

    /** The Core did not take a change. It stays on this device and is sent again with the next Sync. */
    data object ChangeRejected : Failure

    /** The local database could not store something. */
    data object StorageFailed : Failure
}
