package mhc.privatecloud

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.Device
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.HomeView

/** Who is signed in, for the Admin the way to the Backup, the devices, the state of the Core, and the sign-out. The flow is in [HomeFlow]. */
@Composable
fun AccountScreen(viewState: MutableState<HomeView>, app: AppActions, address: CoreAddress, waitingCount: Int, onOpenBackup: () -> Unit) {
    var view by viewState
    val flow = app.flow
    val scope = rememberCoroutineScope()

    LoadCoreState(viewState, flow)
    // Loading the overview also checks whether the Session is still valid.
    LaunchedEffect(address, view.refreshCount) {
        val overview = app.account(address).overview()
        view = flow.overviewLoaded(view, overview)
    }

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val (overview, failure) = view.account
        Heading(overview?.userName ?: stringResource(R.string.account_title))
        if (overview != null) {
            if (overview.isAdmin) {
                Row(
                    modifier = Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onOpenBackup).heightIn(min = 48.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(stringResource(R.string.backup_title), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                    Text(
                        stringResource(R.string.path_separator),
                        Modifier.clearAndSetSemantics {
                        },
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
            Text(
                stringResource(R.string.devices_title),
                modifier = Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleMedium,
            )
            overview.devices.forEach { device ->
                DeviceRow(device) { id ->
                    scope.launch {
                        val result = app.account(address).signOutDevice(id)
                        view = flow.deviceSignedOut(view, result)
                    }
                }
            }
        } else if (failure == null) {
            Text(stringResource(R.string.account_loading), style = MaterialTheme.typography.bodyLarge)
        }
        failure?.let { FailureText(it) }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { CoreStateText(view.state, isQuiet = true) }
            TextButton(onClick = { view = flow.refresh(view) }) { Text(stringResource(R.string.refresh)) }
        }
        SignOutButton(waitingCount, onSignOut = { app.signOut(viewState, address) })
    }
}

/** Signing out deletes the Items from this device. If some of them wait for the Sync, the App asks first. */
@Composable
private fun SignOutButton(waitingCount: Int, onSignOut: () -> Unit) {
    var isAsking by rememberSaveable { mutableStateOf(false) }
    TextButton(onClick = { if (waitingCount > 0) isAsking = true else onSignOut() }) { Text(stringResource(R.string.sign_out)) }
    if (isAsking) {
        ConfirmationDialog(
            text = pluralStringResource(R.plurals.sign_out_warning, waitingCount, waitingCount),
            confirmation = stringResource(R.string.sign_out_anyway),
            onConfirm = onSignOut,
            onDismiss = { isAsking = false },
        )
    }
}

@Composable
private fun DeviceRow(device: Device, onSignOut: (String) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(modifier = Modifier.weight(1f)) {
            val name = device.name ?: stringResource(R.string.device_without_name)
            Text(if (device.isCurrent) stringResource(R.string.device_current, name) else name, style = MaterialTheme.typography.bodyLarge)
            Text(stringResource(R.string.device_last_used, dateText(device.lastUsedAt)), style = MaterialTheme.typography.bodyMedium)
        }
        // The button below the list signs out this device.
        if (!device.isCurrent) {
            OutlinedButton(onClick = { onSignOut(device.id) }) { Text(stringResource(R.string.device_sign_out)) }
        }
    }
}
