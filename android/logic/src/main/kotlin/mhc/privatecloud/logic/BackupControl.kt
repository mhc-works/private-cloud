package mhc.privatecloud.logic

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import mhc.privatecloud.api.apis.DefaultApi
import mhc.privatecloud.api.models.Backup
import mhc.privatecloud.api.models.BackupDiskError
import mhc.privatecloud.api.models.BackupInterval
import mhc.privatecloud.api.models.BackupPasswordState
import mhc.privatecloud.api.models.BackupSettings
import mhc.privatecloud.api.models.BackupTargetStatus
import mhc.privatecloud.api.models.ChangeBackupHealthchecksRequest
import mhc.privatecloud.api.models.ChangeBackupProviderRequest
import mhc.privatecloud.api.models.ChangeBackupSettingsRequest
import mhc.privatecloud.api.models.ChooseBackupDiskRequest
import mhc.privatecloud.api.models.ConfirmBackupPasswordRequest
import mhc.privatecloud.api.models.CreateBackupPasswordRequest
import mhc.privatecloud.api.models.ErrorCode
import mhc.privatecloud.api.models.ProviderCheckState
import java.time.ZoneId
import java.util.UUID

/** The new password of the Backup, until the Admin has stored it. No data class: its text must never reach a log. */
class NewPassword(
    val text: String,
    internal val id: UUID,
    /** There was no password before, so if the Core has one afterwards, it is this one. */
    internal val isFirst: Boolean,
)

/** Everything the page "Backup" shows. */
data class BackupView(
    /** What the Core said last; `null` until it answered. */
    val backup: Backup? = null,
    /** Why [backup] could not be loaded again. */
    val loadFailure: Failure? = null,
    /** An action of the Admin is going on. */
    val isBusy: Boolean = false,
    /** Why the last action did not work. */
    val failure: Failure? = null,
    val newPassword: NewPassword? = null,
    val isSessionEnded: Boolean = false,
)

/** The worst one is the last. */
enum class BackupTargetState { DONE, NO_BACKUP_YET, PROBLEM }

val BackupTargetStatus.state: BackupTargetState
    get() = when {
        error != null || trialError != null -> BackupTargetState.PROBLEM
        lastSuccessAt == null -> BackupTargetState.NO_BACKUP_YET
        else -> BackupTargetState.DONE
    }

/** Of all targets that are on together. */
val Backup.state: BackupTargetState
    get() = maxOf(
        if (settings.diskEnabled) disk.state else BackupTargetState.DONE,
        if (settings.s3Enabled) s3.state else BackupTargetState.DONE,
    )

/** The Core refuses to switch on a target that does not work yet. One that is on stays on. */
val Backup.canUseDisk: Boolean get() = diskConfigured || settings.diskEnabled
val Backup.canUseProvider: Boolean get() = providerCheck?.state == ProviderCheckState.PASSED || settings.s3Enabled

/** Why the Backup cannot use the disk now. A choice that failed before the page was opened has no error any more. */
val Backup.diskProblem: BackupDiskError?
    get() = diskChoice?.run {
        if (isPending) null else error ?: BackupDiskError.NOT_USABLE.takeIf { chosen?.isConnected == true && !diskConfigured }
    }

/** The targets to begin with: those that are switched on, or without any all that work. */
val Backup.suggestsDisk: Boolean get() = if (hasTarget) settings.diskEnabled else canUseDisk
val Backup.suggestsProvider: Boolean get() = if (hasTarget) settings.s3Enabled else canUseProvider
private val Backup.hasTarget get() = settings.diskEnabled || settings.s3Enabled

/** The service on the Pi can change something at any time: it runs by schedule, and shortly after the Backup is turned on. */
private val Backup.canChangeByItself
    get() = settings.enabled || isRunning || providerCheck?.state == ProviderCheckState.PENDING || diskChoice?.isPending == true

/**
 * The Backup of the Core for the Admin (ADR 0018). One object belongs to one visit of the page: it holds the new password
 * only in memory. The page asks the device who is there before it makes one ([PageLock]). The actions return whether they
 * worked.
 */
class BackupControl(
    private val core: CoreConnection,
    private val sessions: SessionStore,
    /** For the messages about the Backup ([BackupAlerts.remember]). */
    private val onLoaded: suspend (Backup) -> Unit = {},
    /** The Backup starts at a time of the Admin, not of the Pi. */
    private val timeZone: () -> ZoneId = ZoneId::systemDefault,
) {
    private val oneAtATime = Mutex()
    private val mutableView = MutableStateFlow(BackupView())
    val view: StateFlow<BackupView> = mutableView.asStateFlow()

    /** Loads the Backup, and again every few seconds while the service on the Pi can change something. It never returns. */
    suspend fun watch(reloadMilliseconds: Long = RELOAD_MILLISECONDS) {
        load()
        // A disk can be connected or gone since the last visit. An older Core has no list, and without an answer the last one stays.
        if (view.value.backup?.diskChoice != null) {
            oneAtATime.withLock {
                request { it.reloadBackupDisks() }
                reload()
            }
        }
        view.map { it.backup?.canChangeByItself == true }.distinctUntilChanged().collectLatest { canChangeByItself ->
            while (canChangeByItself) {
                delay(reloadMilliseconds)
                load()
            }
        }
    }

    suspend fun load() = oneAtATime.withLock { reload() }

    private suspend fun reload() {
        val result = request { it.getBackup() }
        if (result is AccountResult.Ok) onLoaded(result.value)
        mutableView.update {
            when (result) {
                is AccountResult.Ok -> it.copy(backup = result.value, loadFailure = null)
                is AccountResult.Failed -> it.copy(loadFailure = result.failure)
                AccountResult.SessionEnded -> it.copy(isSessionEnded = true)
            }
        }
    }

    // --- Settings ---

    suspend fun switchOn(usesDisk: Boolean, usesProvider: Boolean): Boolean =
        changeSettings { it.copy(enabled = true, diskEnabled = usesDisk, s3Enabled = usesProvider, timeZone = timeZone().id) }

    suspend fun switchOff(): Boolean = changeSettings { it.copy(enabled = false) }

    /** The time zone stays: a journey must not move the time of the Backup unnoticed. */
    suspend fun changeTargets(usesDisk: Boolean, usesProvider: Boolean): Boolean =
        changeSettings { it.copy(diskEnabled = usesDisk, s3Enabled = usesProvider) }

    /** [startTime] is `HH:MM` in the time zone of this device. */
    suspend fun changeSchedule(interval: BackupInterval, startTime: String, keepDays: Int, keepWeeks: Int, keepMonths: Int): Boolean =
        changeSettings {
            it.copy(
                interval = interval,
                startTime = startTime,
                timeZone = timeZone().id,
                keepDays = keepDays,
                keepWeeks = keepWeeks,
                keepMonths = keepMonths,
            )
        }

    private suspend fun changeSettings(change: (BackupSettings) -> BackupSettings): Boolean {
        val seen = view.value.backup?.settings ?: return false
        val settings = change(seen)
        return act {
            if (settings.enabled && !settings.diskEnabled && !settings.s3Enabled) {
                return@act AccountResult.Failed(Failure.BackupTargetMissing)
            }
            // The Core takes all settings at once, so older ones would undo what another device changed.
            val latest = request { it.getBackup() }
            if (latest !is AccountResult.Ok) return@act latest
            if (latest.value.settings != seen) return@act AccountResult.Failed(Failure.BackupChangedMeanwhile)
            val result = request { it.changeBackupSettings(ChangeBackupSettingsRequest(settings)) }
            // The page offers only values that the Core takes. The name of the time zone comes from the device.
            if (result == INVALID_INPUT) AccountResult.Failed(Failure.UnknownTimeZone(settings.timeZone)) else result
        }
    }

    // --- Password ---

    suspend fun createPassword(): Boolean = act {
        val result = request { it.createBackupPassword(CreateBackupPasswordRequest()) }
        if (result is AccountResult.Ok) {
            mutableView.update {
                val isFirst = it.backup?.password == BackupPasswordState.MISSING
                it.copy(newPassword = NewPassword(result.value.password, result.value.id, isFirst))
            }
        }
        result
    }

    /** The Admin has stored the new password. Only now the Backup uses it. */
    suspend fun confirmPassword(): Boolean {
        val password = view.value.newPassword ?: return false
        return act {
            val result = request { it.confirmBackupPassword(ConfirmBackupPasswordRequest(password.id)) }
            // The answer to an earlier attempt can be lost although the Core took the password.
            if (result == NOT_READY && password.isFirst) {
                val latest = request { it.getBackup() }
                if (latest !is AccountResult.Ok) return@act latest
                if (latest.value.password != BackupPasswordState.MISSING) {
                    forgetPassword()
                    return@act latest
                }
            }
            val isExpired = result == NOT_READY
            if (isExpired || result is AccountResult.Ok) forgetPassword()
            if (isExpired) AccountResult.Failed(Failure.BackupPasswordExpired) else result
        }
    }

    fun forgetPassword() = mutableView.update { it.copy(newPassword = null) }

    /** The Admin has read why the last action did not work. */
    fun forgetFailure() = mutableView.update { it.copy(failure = null) }

    // --- Disk ---

    /** The disk before keeps its Backups. The Pi prepares the new one, and [Backup.diskChoice] says when it is done. */
    suspend fun chooseDisk(id: String): Boolean = act {
        val result = request { it.chooseBackupDisk(ChooseBackupDiskRequest(id)) }
        if (result == INVALID_INPUT) AccountResult.Failed(Failure.BackupDiskGone) else result
    }

    suspend fun reloadDisks(): Boolean = act { request { it.reloadBackupDisks() } }

    // --- Healthchecks ---

    /** `null` removes the address. The Core never returns it. */
    suspend fun changeHealthchecks(address: String?): Boolean = act {
        request { it.changeBackupHealthchecks(ChangeBackupHealthchecksRequest(url = address?.trim())) }
    }

    // --- Provider and runs ---

    suspend fun changeProvider(form: ProviderForm): Boolean = act {
        request { it.changeBackupProvider(ChangeBackupProviderRequest(form.provider, form.secretAccessKey)) }
    }

    suspend fun checkProvider(): Boolean = act { request { it.checkBackupProvider() } }

    suspend fun backUpNow(): Boolean = act { request { it.runBackup() } }

    /** One action of the Admin. Afterwards the page shows what the Core really has. */
    private suspend fun act(action: suspend () -> AccountResult<*>): Boolean {
        if (mutableView.getAndUpdate { it.copy(isBusy = true) }.isBusy) return false
        try {
            return oneAtATime.withLock {
                mutableView.update { it.copy(failure = null) }
                val result = action()
                if (result is AccountResult.Failed) mutableView.update { it.copy(failure = result.failure) }
                reload()
                result is AccountResult.Ok
            }
        } finally {
            mutableView.update { it.copy(isBusy = false) }
        }
    }

    private suspend fun <T> request(call: (DefaultApi) -> T): AccountResult<T> = core.requestWithSession(sessions, call)

    private companion object {
        /** The service on the Pi looks for requests as often. */
        const val RELOAD_MILLISECONDS = 5_000L

        val INVALID_INPUT = AccountResult.Failed(Failure.Rejected(ErrorCode.INVALID_INPUT))
        val NOT_READY = AccountResult.Failed(Failure.Rejected(ErrorCode.BACKUP_NOT_READY))
    }
}
