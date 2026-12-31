package mhc.privatecloud

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import mhc.privatecloud.api.models.BackupDiskError
import mhc.privatecloud.api.models.BackupDiskProblem
import mhc.privatecloud.api.models.BackupError
import mhc.privatecloud.api.models.ErrorCode
import mhc.privatecloud.api.models.ProviderError
import mhc.privatecloud.logic.AddressProblem
import mhc.privatecloud.logic.Failure
import mhc.privatecloud.logic.PasskeyProblem
import mhc.privatecloud.logic.PasskeyPurpose
import java.net.HttpURLConnection.HTTP_INTERNAL_ERROR
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

// The texts for the typed results of the logic. Every `when` is exhaustive without `else`, so a new result or error code
// does not compile until it has a text.

@Composable
fun failureText(failure: Failure): String = when (failure) {
    is Failure.Rejected -> stringResource(errorCodeText(failure.code))
    is Failure.UnknownErrorCode -> stringResource(R.string.failure_unknown_error_code, failure.status)
    is Failure.HttpError -> stringResource(
        if (failure.status >= HTTP_INTERNAL_ERROR) R.string.failure_http_server_error else R.string.failure_http_client_error,
        failure.address,
        failure.status,
    )
    Failure.TooManyRequests -> stringResource(R.string.failure_too_many_requests)
    is Failure.Unreachable -> stringResource(R.string.failure_unreachable, failure.address)
    is Failure.TimedOut -> stringResource(R.string.failure_timed_out, failure.address)
    is Failure.UnexpectedAnswer -> stringResource(R.string.failure_unexpected_answer, failure.address)
    is Failure.ForeignPasskeyDomain -> stringResource(R.string.failure_foreign_passkey_domain, failure.address)
    is Failure.HomeNetworkOnly -> stringResource(
        when (failure.purpose) {
            PasskeyPurpose.SETUP -> R.string.failure_home_network_only_setup
            PasskeyPurpose.SIGN_IN, PasskeyPurpose.RECOVERY -> R.string.failure_home_network_only_recovery
        },
    )
    Failure.NameMissing -> stringResource(R.string.failure_name_missing)
    is Failure.NameTooLong -> stringResource(R.string.failure_name_too_long, failure.maximumLength)
    Failure.CodeMissing -> stringResource(R.string.failure_code_missing)
    is Failure.Device -> stringResource(passkeyProblemText(failure.problem))
    is Failure.CompletionUnanswered -> stringResource(
        when (failure.purpose) {
            PasskeyPurpose.SETUP -> R.string.failure_completion_unanswered_setup
            PasskeyPurpose.SIGN_IN -> R.string.failure_completion_unanswered_sign_in
            PasskeyPurpose.RECOVERY -> R.string.failure_completion_unanswered_recovery
        },
        failureText(failure.cause),
    )
    is Failure.SessionNotStored -> stringResource(
        when (failure.purpose) {
            PasskeyPurpose.SETUP -> R.string.failure_session_not_stored_setup
            PasskeyPurpose.SIGN_IN -> R.string.failure_session_not_stored_sign_in
            PasskeyPurpose.RECOVERY -> R.string.failure_session_not_stored_recovery
        },
    )
    Failure.ScreenLockMissing -> stringResource(R.string.failure_screen_lock_missing)
    Failure.PresenceNotChecked -> stringResource(R.string.failure_presence_not_checked)
    Failure.BackupChangedMeanwhile -> stringResource(R.string.failure_backup_changed)
    Failure.BackupTargetMissing -> stringResource(R.string.failure_backup_target_missing)
    Failure.BackupPasswordExpired -> stringResource(R.string.failure_backup_password_expired)
    Failure.BackupDiskGone -> stringResource(R.string.backup_disk_not_listed)
    is Failure.UnknownTimeZone -> stringResource(R.string.failure_unknown_time_zone, failure.timeZone)
    Failure.SessionEnded -> stringResource(R.string.failure_session_ended)
    Failure.ChangeRejected -> stringResource(R.string.failure_change_rejected)
    Failure.StorageFailed -> stringResource(R.string.failure_storage_failed)
}

@StringRes
private fun errorCodeText(code: ErrorCode): Int = when (code) {
    ErrorCode.INVALID_INPUT -> R.string.error_invalid_input
    ErrorCode.UNKNOWN_CEREMONY -> R.string.error_unknown_ceremony
    ErrorCode.PASSKEY_REJECTED -> R.string.error_passkey_rejected
    ErrorCode.NOT_SIGNED_IN -> R.string.error_not_signed_in
    ErrorCode.SIGN_IN_REJECTED -> R.string.error_sign_in_rejected
    ErrorCode.INVALID_CODE -> R.string.error_invalid_code
    ErrorCode.ADMIN_ONLY -> R.string.error_admin_only
    ErrorCode.CONFIRMATION_REJECTED -> R.string.error_confirmation_rejected
    ErrorCode.UNKNOWN_SESSION -> R.string.error_unknown_session
    ErrorCode.UNKNOWN_OPERATION -> R.string.error_unknown_operation
    ErrorCode.SETUP_COMPLETED -> R.string.error_setup_completed
    ErrorCode.BACKUP_NOT_READY -> R.string.error_backup_not_ready
    ErrorCode.INTERNAL -> R.string.error_internal
    ErrorCode.UNAVAILABLE -> R.string.error_unavailable
}

@StringRes
fun backupErrorText(error: BackupError): Int = when (error) {
    BackupError.DUMP_FAILED -> R.string.backup_error_dump_failed
    BackupError.DISK_MISSING -> R.string.backup_error_disk_missing
    BackupError.DISK_FULL -> R.string.backup_error_disk_full
    BackupError.TARGET_FAILED -> R.string.backup_error_target_failed
    BackupError.PROVIDER_NOT_CHECKED -> R.string.backup_error_provider_not_checked
    BackupError.WRONG_PASSWORD -> R.string.backup_error_wrong_password
    BackupError.CLEANUP_FAILED -> R.string.backup_error_cleanup_failed
    BackupError.NOT_RESTORABLE -> R.string.backup_error_not_restorable
    BackupError.INTERRUPTED -> R.string.backup_error_interrupted
}

@StringRes
fun diskErrorText(error: BackupDiskError): Int = when (error) {
    BackupDiskError.NO_ANSWER -> R.string.backup_disk_no_answer
    BackupDiskError.NOT_LISTED -> R.string.backup_disk_not_listed
    BackupDiskError.NOT_USABLE -> R.string.backup_disk_not_usable
}

@StringRes
fun diskProblemText(problem: BackupDiskProblem): Int = when (problem) {
    BackupDiskProblem.NOT_EXT4 -> R.string.backup_disk_not_ext4
    BackupDiskProblem.ID_NOT_UNIQUE -> R.string.backup_disk_id_not_unique
}

@StringRes
fun providerErrorText(error: ProviderError): Int = when (error) {
    ProviderError.UNREACHABLE -> R.string.backup_provider_unreachable
    ProviderError.UNKNOWN_BUCKET -> R.string.backup_provider_unknown_bucket
    ProviderError.WRONG_KEY -> R.string.backup_provider_wrong_key
    ProviderError.MISSING_RIGHTS -> R.string.backup_provider_missing_rights
}

@StringRes
private fun passkeyProblemText(problem: PasskeyProblem): Int = when (problem) {
    PasskeyProblem.NO_PROVIDER -> R.string.passkey_problem_no_provider
    PasskeyProblem.NO_PASSKEY -> R.string.passkey_problem_no_passkey
    PasskeyProblem.APP_NOT_LINKED -> R.string.passkey_problem_app_not_linked
    PasskeyProblem.INTERRUPTED -> R.string.passkey_problem_interrupted
    PasskeyProblem.OTHER -> R.string.passkey_problem_other
}

@StringRes
fun addressProblemText(problem: AddressProblem): Int = when (problem) {
    AddressProblem.EMPTY -> R.string.address_problem_empty
    AddressProblem.NOT_ENCRYPTED -> R.string.address_problem_not_encrypted
    AddressProblem.NOT_A_HOST -> R.string.address_problem_not_a_host
}

/** Date and time as on the clock of this device. */
@Composable
fun dateText(time: OffsetDateTime): String {
    val format = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT).localizedBy(textLocale())
    return time.atZoneSameInstant(ZoneId.systemDefault()).format(format)
}

/** The locale of the texts on the screen: with a system language without translation, dates are English like the texts. */
@Composable
fun textLocale(): Locale {
    val language = stringResource(R.string.language)
    val locales = LocalConfiguration.current.locales
    return (0 until locales.size()).map(locales::get).firstOrNull { it.language == language } ?: Locale.of(language)
}
