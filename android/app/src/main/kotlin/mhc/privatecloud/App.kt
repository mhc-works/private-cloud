package mhc.privatecloud

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.Account
import mhc.privatecloud.logic.BackupControl
import mhc.privatecloud.logic.Checklists
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.HomeSection
import mhc.privatecloud.logic.HomeView
import mhc.privatecloud.logic.LocalItems
import mhc.privatecloud.logic.PasskeyAccess
import mhc.privatecloud.logic.SessionStore
import mhc.privatecloud.logic.Sync
import mhc.privatecloud.logic.SyncResult
import mhc.privatecloud.logic.SyncStatus

/** The logic behind the screens; the Activity connects it with the device. */
class AppActions(
    val flow: HomeFlow,
    val sessions: SessionStore,
    val items: LocalItems,
    val sync: Sync,
    val checklists: Checklists,
    /** Lives as long as the process: a change or a sign-out ends even if the User leaves the page. */
    val scope: CoroutineScope,
    val passkeyAccess: (CoreAddress) -> PasskeyAccess,
    val account: (CoreAddress) -> Account,
    val backup: (CoreAddress) -> BackupControl,
    /** The page "Backup" is to be opened; whoever opens it sets this back. */
    val isBackupRequested: MutableStateFlow<Boolean>,
) {
    fun signOut(viewState: MutableState<HomeView>, address: CoreAddress) {
        scope.launch {
            val result = account(address).signOut()
            viewState.value = flow.signedOut(viewState.value, result)
            sync.request() // tells also an Activity that Android created meanwhile
        }
    }
}

/** Without a Session the App shows the way to the Core; with one it opens the areas as soon as it knows whose Items these are. */
@Composable
fun App(app: AppActions) {
    val flow = app.flow
    // After a rotation the typed address and the name stay; Setup Code and Recovery Code are not kept.
    val viewState = rememberSaveable(
        saver = listSaver<MutableState<HomeView>, String>(
            save = { listOf(it.value.addressInput, it.value.setup.name) },
            restore = { (addressInput, name) ->
                mutableStateOf(flow.setupNameChanged(flow.addressChanged(flow.start(), addressInput), name))
            },
        ),
    ) { mutableStateOf(flow.start()) }
    var view by viewState
    val status by app.sync.status.collectAsState()
    val waitingCount by app.items.waitingCount.collectAsState(initial = 0)
    val storedCount by app.items.storedCount.collectAsState(initial = 0)

    LaunchedEffect(view.address) { view.address?.let { app.items.deleteUnlessFrom(it) } }
    LaunchedEffect(view.isSignedIn) { if (view.isSignedIn) app.sync.request() }
    LaunchedEffect(status, view.isSignedIn) { if (status.result == SyncResult.NoSession) view = flow.syncFinished(view) }

    val address = view.address
    if (view.section != HomeSection.ACCOUNT || address == null) {
        HomeScreen(viewState, app, storedCount)
        return
    }
    val areItemsOpen by remember { app.items.areOpenIn(app.sessions) }.collectAsState(initial = null)
    when (areItemsOpen) {
        true -> Areas(
            app,
            status,
            waitingCount,
            account = { onOpenBackup -> AccountScreen(viewState, app, address, waitingCount, onOpenBackup) },
            backup = {
                LockedPage(stringResource(R.string.backup_title)) { isOpen -> BackupScreen(app, address, status.hasNetwork, isOpen) }
            },
        )
        false -> OwnerCheckScreen(app, view, status, onSignOut = { app.signOut(viewState, address) })
        null -> Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {} // some milliseconds
    }
}

/** After a sign-in, until the Core has said who the User is: the Items on the device can belong to somebody else. */
@Composable
private fun OwnerCheckScreen(app: AppActions, view: HomeView, status: SyncStatus, onSignOut: () -> Unit) {
    fun decide(change: suspend () -> Unit) {
        app.scope.launch {
            change()
            app.sync.request()
        }
    }
    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(
            modifier = Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium)
            when (val result = if (status.isRunning) null else status.result) {
                null, SyncResult.Done, SyncResult.NoSession ->
                    Text(stringResource(R.string.owner_checking), style = MaterialTheme.typography.bodyLarge)
                is SyncResult.Failed -> {
                    FailureText(result.failure)
                    Button(onClick = app.sync::request) { Text(stringResource(R.string.try_again)) }
                }
                is SyncResult.OtherUser -> {
                    Text(
                        pluralStringResource(
                            if (result.successor == null) R.plurals.owner_other_user else R.plurals.owner_same_name,
                            result.count,
                            result.count,
                        ),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    result.successor?.let { successor ->
                        Button(onClick = { decide { app.items.takeOver(successor) } }) { Text(stringResource(R.string.take_over)) }
                    }
                    OutlinedButton(onClick = { decide { app.items.deleteAll() } }) { Text(stringResource(R.string.delete_and_continue)) }
                }
            }
            view.account.failure?.let { FailureText(it) }
            OutlinedButton(onClick = onSignOut) { Text(stringResource(R.string.sign_out)) }
        }
    }
}
