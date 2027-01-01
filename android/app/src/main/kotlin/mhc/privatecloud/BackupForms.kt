package mhc.privatecloud

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import mhc.privatecloud.api.models.BackupInterval
import mhc.privatecloud.api.models.BackupProvider
import mhc.privatecloud.api.models.BackupSettings
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.KEEP_DAYS
import mhc.privatecloud.logic.KEEP_MONTHS
import mhc.privatecloud.logic.KEEP_WEEKS
import mhc.privatecloud.logic.NewPassword
import mhc.privatecloud.logic.ProviderField
import mhc.privatecloud.logic.ProviderForm
import mhc.privatecloud.logic.isHealthchecksAddress
import mhc.privatecloud.logic.toNumberIn
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// --- Password ---

/** The only time that the password is visible: the Admin stores it and confirms that. Until then nothing uses it. */
@Composable
fun NewPasswordSection(password: NewPassword, address: CoreAddress, isBusy: Boolean, actions: BackupActions) {
    val context = LocalContext.current
    val label = stringResource(R.string.backup_password_label)
    NoScreenshots()
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            stringResource(R.string.backup_password_new_title),
            modifier = Modifier.semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        Text(password.text, style = MaterialTheme.typography.titleLarge.copy(fontFamily = FontFamily.Monospace))
        OutlinedButton(onClick = { copySecret(context, label, password.text) }) { Text(stringResource(R.string.backup_password_copy)) }
        Text(stringResource(R.string.backup_password_new_text), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(R.string.backup_also_store),
            modifier = Modifier.padding(top = 12.dp).semantics { heading() },
            style = MaterialTheme.typography.titleMedium,
        )
        Text(stringResource(R.string.backup_store_domain, address.text), style = MaterialTheme.typography.bodyLarge)
        Text(stringResource(R.string.backup_store_provider), style = MaterialTheme.typography.bodyLarge)
        Button(onClick = { actions.run { confirmPassword() } }, enabled = !isBusy) { Text(stringResource(R.string.backup_password_stored)) }
        TextButton(onClick = actions::forgetPassword, enabled = !isBusy) { Text(stringResource(R.string.backup_password_discard)) }
    }
}

/** While this is on the screen: no screenshot, no recording, no preview among the recent Apps. */
@Composable
private fun NoScreenshots() {
    val window = LocalActivity.current?.window ?: return
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
}

/** Android then hides the text in its preview of the clipboard. */
private fun copySecret(context: Context, label: String, secret: String) {
    val clip = ClipData.newPlainText(label, secret)
    clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
}

// --- Schedule ---

@Composable
fun ScheduleContent(settings: BackupSettings, actions: BackupActions) {
    var isEditing by rememberSaveable { mutableStateOf(false) }
    // While the Backup is off its time belongs to no zone: turning it on takes that of this device.
    val otherZone = settings.timeZone.takeIf { settings.enabled && it != ZoneId.systemDefault().id }
    if (isEditing) {
        ScheduleFields(settings, otherZone, actions, onClose = { isEditing = false })
        return
    }
    val time = LocalTime.parse(settings.startTime).format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).localizedBy(textLocale()))
    val schedule = when (settings.interval) {
        BackupInterval.EVERY_6_HOURS -> R.string.backup_every_6_hours
        BackupInterval.EVERY_12_HOURS -> R.string.backup_every_12_hours
        BackupInterval.DAILY -> R.string.backup_daily
        BackupInterval.WEEKLY -> R.string.backup_weekly
    }
    Text(stringResource(schedule, time), style = MaterialTheme.typography.bodyLarge)
    if (otherZone != null) Text(stringResource(R.string.backup_time_zone, otherZone), style = MaterialTheme.typography.bodyLarge)
    val kept = listOf(
        R.plurals.backup_keep_days to settings.keepDays,
        R.plurals.backup_keep_weeks to settings.keepWeeks,
        R.plurals.backup_keep_months to settings.keepMonths,
    ).filter { (_, count) -> count > 0 }.map { (text, count) -> pluralStringResource(text, count, count) }
    Text(stringResource(R.string.backup_kept, kept.joinToString()), style = MaterialTheme.typography.bodyLarge)
    TextButton(onClick = { isEditing = true }, enabled = actions.canChange) { Text(stringResource(R.string.backup_change)) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ScheduleFields(settings: BackupSettings, otherZone: String?, actions: BackupActions, onClose: () -> Unit) {
    var interval by rememberSaveable { mutableStateOf(settings.interval) }
    val storedTime = LocalTime.parse(settings.startTime)
    val time = rememberTimePickerState(storedTime.hour, storedTime.minute)
    var keepDays by rememberSaveable { mutableStateOf(settings.keepDays.toString()) }
    var keepWeeks by rememberSaveable { mutableStateOf(settings.keepWeeks.toString()) }
    var keepMonths by rememberSaveable { mutableStateOf(settings.keepMonths.toString()) }

    Column {
        for (choice in BackupInterval.entries) {
            ChoiceRow(stringResource(intervalText(choice)), isSelected = choice == interval, onSelect = { interval = choice })
        }
    }
    Text(stringResource(R.string.backup_time), style = MaterialTheme.typography.titleMedium)
    TimeInput(time)
    if (otherZone != null) {
        Text(
            stringResource(R.string.backup_new_time_zone, otherZone, ZoneId.systemDefault().id),
            style = MaterialTheme.typography.bodyMedium,
        )
    }
    Text(stringResource(R.string.backup_keep_title), style = MaterialTheme.typography.titleMedium)
    Text(stringResource(R.string.backup_keep_text), style = MaterialTheme.typography.bodyMedium)
    NumberField(R.string.backup_days, keepDays, KEEP_DAYS) { keepDays = it }
    NumberField(R.string.backup_weeks, keepWeeks, KEEP_WEEKS) { keepWeeks = it }
    NumberField(R.string.backup_months, keepMonths, KEEP_MONTHS) { keepMonths = it }

    val days = keepDays.toNumberIn(KEEP_DAYS)
    val weeks = keepWeeks.toNumberIn(KEEP_WEEKS)
    val months = keepMonths.toNumberIn(KEEP_MONTHS)
    SaveButtons(canSave = actions.canChange && days != null && weeks != null && months != null, onClose) {
        if (days != null && weeks != null && months != null) {
            val startTime = LocalTime.of(time.hour, time.minute).toString() // always `HH:MM` without seconds
            actions.run(onDone = onClose) { changeSchedule(interval, startTime, days, weeks, months) }
        }
    }
}

@StringRes
private fun intervalText(interval: BackupInterval) = when (interval) {
    BackupInterval.EVERY_6_HOURS -> R.string.backup_interval_6_hours
    BackupInterval.EVERY_12_HOURS -> R.string.backup_interval_12_hours
    BackupInterval.DAILY -> R.string.backup_interval_daily
    BackupInterval.WEEKLY -> R.string.backup_interval_weekly
}

@Composable
private fun NumberField(@StringRes label: Int, text: String, range: IntRange, onChange: (String) -> Unit) {
    OutlinedTextField(
        value = text,
        onValueChange = onChange,
        modifier = Modifier.fillMaxWidth(),
        singleLine = true,
        isError = text.toNumberIn(range) == null,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        supportingText = { Text(stringResource(R.string.backup_range, range.first, range.last)) },
        label = { Text(stringResource(label)) },
    )
}

// --- Healthchecks ---

/** The address is a secret: the Core never returns it, and it is never in a saved state. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HealthchecksContent(isSet: Boolean, actions: BackupActions) {
    var isEditing by rememberSaveable { mutableStateOf(false) }
    var address by remember { mutableStateOf("") }
    var showsProblem by remember { mutableStateOf(false) }
    val close = {
        isEditing = false
        address = ""
        showsProblem = false
    }
    Text(stringResource(R.string.backup_healthchecks_text), style = MaterialTheme.typography.bodyMedium)
    if (isEditing) {
        OutlinedTextField(
            value = address,
            onValueChange = { address = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            isError = showsProblem && !address.isHealthchecksAddress(),
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password),
            supportingText = { Text(stringResource(R.string.backup_healthchecks_help)) },
            label = { Text(stringResource(R.string.backup_healthchecks_address)) },
        )
        SaveButtons(canSave = actions.canChange, close) {
            showsProblem = true
            if (address.isHealthchecksAddress()) actions.run(onDone = close) { changeHealthchecks(address) }
        }
        return
    }
    Text(
        stringResource(if (isSet) R.string.backup_healthchecks_set else R.string.backup_healthchecks_off),
        style = MaterialTheme.typography.bodyLarge,
    )
    FlowRow {
        TextButton(onClick = { isEditing = true }, enabled = actions.canChange) {
            Text(stringResource(if (isSet) R.string.backup_healthchecks_replace else R.string.backup_healthchecks_enter))
        }
        if (isSet) {
            TextButton(onClick = { actions.run { changeHealthchecks(null) } }, enabled = actions.canChange) {
                Text(stringResource(R.string.backup_healthchecks_remove))
            }
        }
    }
}

// --- Provider ---

/** The secret key is never in a saved state, so after a rotation the Admin types the access again. */
@Composable
fun ProviderFields(current: BackupProvider?, actions: BackupActions, onClose: () -> Unit) {
    var form by remember { mutableStateOf(ProviderForm(current)) }
    var showsProblems by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (field in ProviderField.entries) {
            val (label, help) = providerFieldTexts(field, hasAccess = current != null)
            val isSecret = field == ProviderField.SECRET_ACCESS_KEY
            OutlinedTextField(
                value = form.text(field),
                onValueChange = { form = form.with(field, it) },
                modifier = Modifier.fillMaxWidth(),
                singleLine = true,
                isError = showsProblems && !form.isValid(field),
                visualTransformation = if (isSecret) PasswordVisualTransformation() else VisualTransformation.None,
                keyboardOptions = KeyboardOptions(
                    autoCorrectEnabled = false,
                    keyboardType = if (isSecret) KeyboardType.Password else KeyboardType.Uri,
                ),
                supportingText = { Text(stringResource(help)) },
                label = { Text(stringResource(label)) },
            )
        }
        SaveButtons(canSave = actions.canChange, onClose) {
            showsProblems = true
            if (form.isComplete) actions.run(onDone = onClose) { changeProvider(form) }
        }
    }
}

/** The name of a field and what belongs into it. */
private fun providerFieldTexts(field: ProviderField, hasAccess: Boolean): Pair<Int, Int> = when (field) {
    ProviderField.ENDPOINT -> R.string.backup_endpoint to R.string.backup_endpoint_help
    ProviderField.REGION -> R.string.backup_region to R.string.backup_region_help
    ProviderField.BUCKET -> R.string.backup_bucket to R.string.backup_bucket_help
    ProviderField.FOLDER -> R.string.backup_folder to R.string.backup_folder_help
    ProviderField.ACCESS_KEY_ID -> R.string.backup_key_id to R.string.backup_key_id_help
    ProviderField.SECRET_ACCESS_KEY ->
        R.string.backup_secret_key to (if (hasAccess) R.string.backup_secret_key_again else R.string.backup_secret_key_help)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SaveButtons(canSave: Boolean, onCancel: () -> Unit, onSave: () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Button(onClick = onSave, enabled = canSave) { Text(stringResource(R.string.save)) }
        TextButton(onClick = onCancel) { Text(stringResource(R.string.cancel)) }
    }
}
