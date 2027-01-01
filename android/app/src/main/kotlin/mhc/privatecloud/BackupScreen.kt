package mhc.privatecloud

import android.Manifest
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import mhc.privatecloud.api.models.Backup
import mhc.privatecloud.api.models.BackupError
import mhc.privatecloud.api.models.BackupPasswordState
import mhc.privatecloud.api.models.BackupTargetStatus
import mhc.privatecloud.api.models.ProviderCheck
import mhc.privatecloud.api.models.ProviderCheckState
import mhc.privatecloud.logic.BackupControl
import mhc.privatecloud.logic.BackupTargetState
import mhc.privatecloud.logic.BackupView
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.Failure
import mhc.privatecloud.logic.canUseDisk
import mhc.privatecloud.logic.canUseProvider
import mhc.privatecloud.logic.state
import mhc.privatecloud.logic.suggestsDisk
import mhc.privatecloud.logic.suggestsProvider
import java.time.OffsetDateTime

/** What the sections of the page need to change the Backup. */
class BackupActions(
    private val control: BackupControl,
    private val scope: CoroutineScope,
    val canChange: Boolean,
    /** Asks for the permission to show messages, if the App does not have it. */
    val askForMessages: () -> Unit,
) {
    /** [onDone] runs only if the action worked. */
    fun run(onDone: () -> Unit = {}, action: suspend BackupControl.() -> Boolean) {
        scope.launch { if (control.action()) onDone() }
    }

    fun load() {
        scope.launch { control.load() }
    }

    fun forgetPassword() = control.forgetPassword()
}

/** The page of the Admin: at first three steps that turn the Backup on, later its state and its settings. */
@Composable
fun BackupScreen(app: AppActions, address: CoreAddress, hasNetwork: Boolean, isOpen: Boolean) {
    val control = remember(address) { app.backup(address) }
    val view by control.view.collectAsState()
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // Here, because the steps of the setup are gone as soon as the Backup is on.
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}

    // Also when the network is back.
    LaunchedEffect(control, hasNetwork) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { control.watch() } }
    // The Sync notices that the Session is gone, and the App leads to the sign-in.
    LaunchedEffect(view.isSessionEnded) { if (view.isSessionEnded) app.sync.request() }

    val canChange = hasNetwork && view.loadFailure == null && !view.isBusy
    val actions = BackupActions(control, scope, canChange) { permission.launch(Manifest.permission.POST_NOTIFICATIONS) }
    BackupContent(view, hasNetwork, address, actions)
    if (isOpen) view.failure?.let { FailureDialog(it, onDismiss = control::forgetFailure) }
}

@Composable
fun BackupContent(view: BackupView, hasNetwork: Boolean, address: CoreAddress, actions: BackupActions) {
    val backup = view.backup
    val newPassword = view.newPassword
    key(newPassword != null) {
        // each of the two starts at its top
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            Heading(stringResource(R.string.backup_title))
            when {
                newPassword != null -> NewPasswordSection(newPassword, address, isBusy = view.isBusy, actions)
                !hasNetwork -> Text(stringResource(R.string.backup_offline), style = MaterialTheme.typography.bodyLarge)
                view.loadFailure != null -> Column {
                    view.loadFailure?.let { FailureText(it) }
                    TextButton(onClick = actions::load) { Text(stringResource(R.string.try_again)) }
                }
                backup == null -> Text(stringResource(R.string.backup_loading), style = MaterialTheme.typography.bodyLarge)
            }
            if (newPassword == null && backup != null) {
                if (backup.settings.enabled) BackupSections(backup, actions) else SetupSteps(backup, actions)
            }
        }
    }
}

@Composable
private fun FailureDialog(failure: Failure, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.backup_action_failed)) },
        text = {
            Text(failureText(failure), Modifier.verticalScroll(rememberScrollState()), style = MaterialTheme.typography.bodyLarge)
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) } },
    )
}

/** Password, targets, on. Without a password the later steps show only their names. */
@Composable
private fun SetupSteps(backup: Backup, actions: BackupActions) {
    var chosenDisk by rememberSaveable { mutableStateOf<Boolean?>(null) }
    var chosenProvider by rememberSaveable { mutableStateOf<Boolean?>(null) }
    val usesDisk = (chosenDisk ?: backup.suggestsDisk) && backup.canUseDisk
    val usesProvider = (chosenProvider ?: backup.suggestsProvider) && backup.canUseProvider
    val hasPassword = backup.password != BackupPasswordState.MISSING

    Text(stringResource(R.string.backup_intro), style = MaterialTheme.typography.bodyLarge)
    Section(step(1, R.string.backup_password_title)) { PasswordContent(backup.password, actions) }
    Section(step(2, R.string.backup_targets_title)) {
        if (hasPassword) {
            Text(stringResource(R.string.backup_targets_text), style = MaterialTheme.typography.bodyLarge)
            // Nothing runs yet, so the choice goes to the Core together with the last step.
            DiskTarget(backup, usesDisk, actions) { chosenDisk = it }
            ProviderTarget(backup, usesProvider, actions) { chosenProvider = it }
        }
    }
    Section(step(3, R.string.backup_switch_on_title)) {
        if (hasPassword) {
            ScheduleContent(backup.settings, actions)
            Button(onClick = {
                actions.run(onDone = actions.askForMessages) { switchOn(usesDisk, usesProvider) }
            }, enabled = actions.canChange && (usesDisk || usesProvider)) {
                Text(stringResource(R.string.backup_switch_on))
            }
        }
    }
}

@Composable
private fun step(number: Int, title: Int) = stringResource(R.string.backup_step, number, stringResource(title))

@Composable
private fun BackupSections(backup: Backup, actions: BackupActions) {
    val settings = backup.settings
    MessagesWarning()
    RunSection(backup, actions)
    Section(stringResource(R.string.backup_targets_title)) {
        DiskTarget(backup, settings.diskEnabled, actions) {
            actions.run { changeTargets(usesDisk = it, usesProvider = settings.s3Enabled) }
        }
        ProviderTarget(backup, settings.s3Enabled, actions) {
            actions.run { changeTargets(usesDisk = settings.diskEnabled, usesProvider = it) }
        }
    }
    Section(stringResource(R.string.backup_schedule_title)) { ScheduleContent(settings, actions) }
    Section(stringResource(R.string.backup_password_title)) { PasswordContent(backup.password, actions) }
    // An older Core knows nothing about Healthchecks.
    backup.healthchecksSet?.let { isSet ->
        Section(stringResource(R.string.backup_healthchecks)) { HealthchecksContent(isSet, actions) }
    }
    TextButton(onClick = { actions.run { switchOff() } }, enabled = actions.canChange) { Text(stringResource(R.string.backup_switch_off)) }
}

/** Says if Android does not let the messages about the Backup show, and leads to its settings. */
@Composable
private fun MessagesWarning() {
    val context = LocalContext.current
    var areAllowed by remember { mutableStateOf(true) }
    // The User comes back from the settings or from the question of Android.
    LifecycleResumeEffect(context) {
        areAllowed = (context.applicationContext as PrivateCloudApplication).notifications.areAllowed
        onPauseOrDispose {}
    }
    if (areAllowed) return
    Column {
        Warning(stringResource(R.string.backup_messages_off))
        TextButton(onClick = { context.startActivity(notificationSettings(context)) }) {
            Text(stringResource(R.string.backup_messages_allow))
        }
    }
}

private fun notificationSettings(context: Context) =
    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)

@Composable
private fun Section(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, modifier = Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        content()
    }
}

@Composable
private fun RunSection(backup: Backup, actions: BackupActions) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        // A screen reader says when the run has ended.
        val modifier = Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
        if (backup.isRunning) {
            InProgress(stringResource(R.string.backup_running), modifier)
        } else {
            val text = when (backup.state) {
                BackupTargetState.DONE -> R.string.backup_finished_done
                BackupTargetState.NO_BACKUP_YET -> R.string.backup_state_none
                BackupTargetState.PROBLEM -> R.string.backup_finished_problem
            }
            IconText(modifier, icon = { StateIcon(backup.state, description = null) }, stringResource(text))
        }
        Button(onClick = { actions.run { backUpNow() } }, enabled = actions.canChange && !backup.isRunning) {
            Text(stringResource(R.string.backup_now))
        }
    }
}

@Composable
private fun DiskTarget(backup: Backup, isOn: Boolean, actions: BackupActions, onSwitch: (Boolean) -> Unit) {
    val canSwitch = actions.canChange && backup.canUseDisk
    Target(stringResource(R.string.backup_disk), R.string.backup_last_success, backup.disk, isOn, canSwitch, onSwitch) {
        DiskDetails(backup, actions)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ProviderTarget(backup: Backup, isOn: Boolean, actions: BackupActions, onSwitch: (Boolean) -> Unit) {
    var isEditing by rememberSaveable { mutableStateOf(false) }
    val provider = backup.provider
    val canSwitch = actions.canChange && backup.canUseProvider
    Target(stringResource(R.string.backup_provider), R.string.backup_last_sent, backup.s3, isOn, canSwitch, onSwitch) {
        if (isEditing) {
            ProviderFields(provider, actions, onClose = { isEditing = false })
            return@Target
        }
        if (provider == null) {
            Text(stringResource(R.string.backup_provider_missing), style = MaterialTheme.typography.bodyMedium)
        } else {
            // Where data leaves the house to.
            Text(
                stringResource(R.string.backup_outflow, provider.endpoint, provider.bucket, provider.folder),
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(stringResource(R.string.backup_secret_set), style = MaterialTheme.typography.bodyMedium)
            backup.providerCheck?.let { ProviderCheckResult(it) }
        }
        FlowRow {
            if (provider != null) {
                TextButton(
                    onClick = { actions.run { checkProvider() } },
                    enabled = actions.canChange && backup.providerCheck?.state != ProviderCheckState.PENDING,
                ) { Text(stringResource(R.string.backup_check)) }
            }
            TextButton(onClick = { isEditing = true }, enabled = actions.canChange) {
                Text(stringResource(if (provider == null) R.string.backup_provider_enter else R.string.backup_provider_change))
            }
        }
    }
}

/** One place for the Backups: whether it is on, how it went there, and [details] of its own. */
@Composable
private fun Target(
    name: String,
    lastSuccess: Int,
    status: BackupTargetStatus,
    isOn: Boolean,
    canSwitch: Boolean,
    onSwitch: (Boolean) -> Unit,
    details: @Composable ColumnScope.() -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        val hasRun = status.lastRunAt != null
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .toggleable(value = isOn, enabled = canSwitch, role = Role.Switch, onValueChange = onSwitch),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(name, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            if (hasRun) StateIcon(status.state, targetStateText(status.state))
            Switch(checked = isOn, onCheckedChange = null, enabled = canSwitch)
        }
        if (isOn || hasRun) {
            LastTime(lastSuccess, status.lastSuccessAt, R.string.backup_never)
            ErrorLine(status.error, status.lastRunAt)
            LastTime(R.string.backup_last_trial, status.lastTrialSuccessAt, R.string.backup_trial_never)
            ErrorLine(status.trialError, status.lastTrialAt)
        }
        details()
    }
}

@Composable
private fun LastTime(label: Int, time: OffsetDateTime?, never: Int) =
    Text(stringResource(label, time?.let { dateText(it) } ?: stringResource(never)), style = MaterialTheme.typography.bodyMedium)

@Composable
private fun ErrorLine(error: BackupError?, time: OffsetDateTime?) {
    if (error == null) return
    val text = stringResource(backupErrorText(error))
    Text(
        if (time == null) text else stringResource(R.string.backup_failed_at, dateText(time), text),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.error,
    )
}

@Composable
private fun ProviderCheckResult(check: ProviderCheck) {
    val modifier = Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
    when (check.state) {
        ProviderCheckState.PENDING -> InProgress(stringResource(R.string.backup_check_pending), modifier)
        ProviderCheckState.PASSED -> {
            IconText(modifier, { StateIcon(BackupTargetState.DONE, description = null) }, stringResource(R.string.backup_check_passed))
            if (check.keepsVersions == false) Warning(stringResource(R.string.backup_warning_versions))
            if (check.keyDeletesVersions == true) Warning(stringResource(R.string.backup_warning_key))
        }
        ProviderCheckState.FAILED -> IconText(
            modifier,
            { StateIcon(BackupTargetState.PROBLEM, description = null) },
            check.error?.let { stringResource(providerErrorText(it)) } ?: stringResource(R.string.backup_state_problem),
        )
    }
}

@Composable
fun Warning(text: String) = IconText(
    icon = { Icon(painterResource(R.drawable.ic_warning), contentDescription = null, tint = PrivateCloudColors.warning) },
    text = text,
)

@Composable
fun InProgress(text: String, modifier: Modifier) = IconText(modifier, { CircularProgressIndicator(Modifier.size(24.dp)) }, text)

@Composable
private fun IconText(modifier: Modifier = Modifier, icon: @Composable () -> Unit, text: String) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        icon()
        Text(text, style = MaterialTheme.typography.bodyLarge)
    }
}

/** The same signs as for the Sync. [description] is `null` if a text beside it says the same. */
@Composable
private fun StateIcon(state: BackupTargetState, description: String?) {
    val (icon, color) = when (state) {
        BackupTargetState.DONE -> R.drawable.ic_sync_done to PrivateCloudColors.ok
        BackupTargetState.NO_BACKUP_YET -> R.drawable.ic_sync_waiting to PrivateCloudColors.warning
        BackupTargetState.PROBLEM -> R.drawable.ic_sync_problem to MaterialTheme.colorScheme.error
    }
    Icon(painterResource(icon), contentDescription = description, tint = color)
}

@Composable
private fun targetStateText(state: BackupTargetState) = stringResource(
    when (state) {
        BackupTargetState.DONE -> R.string.backup_state_done
        BackupTargetState.NO_BACKUP_YET -> R.string.backup_state_none
        BackupTargetState.PROBLEM -> R.string.backup_state_problem
    },
)

@Composable
private fun PasswordContent(state: BackupPasswordState, actions: BackupActions) {
    val create = { actions.run { createPassword() } }
    when (state) {
        BackupPasswordState.MISSING -> {
            Text(stringResource(R.string.backup_password_missing), style = MaterialTheme.typography.bodyLarge)
            Button(onClick = create, enabled = actions.canChange) { Text(stringResource(R.string.backup_password_create)) }
        }
        BackupPasswordState.CONFIRMED -> {
            Text(stringResource(R.string.backup_password_confirmed), style = MaterialTheme.typography.bodyLarge)
            TextButton(onClick = create, enabled = actions.canChange) { Text(stringResource(R.string.backup_password_replace)) }
        }
        BackupPasswordState.IN_USE -> Text(stringResource(R.string.backup_password_in_use), style = MaterialTheme.typography.bodyLarge)
    }
}
