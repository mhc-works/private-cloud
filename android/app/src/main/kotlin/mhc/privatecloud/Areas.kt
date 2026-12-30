package mhc.privatecloud

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import mhc.privatecloud.logic.Area
import mhc.privatecloud.logic.Navigation
import mhc.privatecloud.logic.Page
import mhc.privatecloud.logic.SyncResult
import mhc.privatecloud.logic.SyncStatus

/** The areas of the Superapp with the navigation bar, which stays visible on every page (docs/design.md, Navigation). */
@Composable
fun Areas(app: AppActions, status: SyncStatus, waitingCount: Int, account: @Composable () -> Unit) {
    var navigation by rememberSaveable(
        stateSaver = listSaver<Navigation, String>(save = { it.save() }, restore = { Navigation.restore(it) }),
    ) { mutableStateOf(Navigation()) }
    val pageStates = rememberSaveableStateHolder()
    val checklists by remember { app.checklists.all }.collectAsState(initial = null)
    val syncLine = @Composable { SyncLine(status, waitingCount, onSync = app.sync::request) }
    val open = { page: Page -> navigation = navigation.open(page) }

    BackHandler(enabled = navigation.canGoBack) { navigation = navigation.back() }
    Scaffold(
        bottomBar = {
            NavigationBar {
                for (area in Area.entries) {
                    NavigationBarItem(
                        selected = navigation.current.area == area,
                        onClick = { navigation = navigation.openArea(area) },
                        icon = { Icon(painterResource(areaIcon(area)), contentDescription = null) },
                        label = { Text(stringResource(areaName(area))) },
                    )
                }
            }
        },
    ) { padding ->
        Box(Modifier.padding(padding).consumeWindowInsets(padding).imePadding()) {
            val page = navigation.current
            // A half-typed text and the place in a list stay while the User is on another page.
            pageStates.SaveableStateProvider(page.toString()) {
                when (page) {
                    Page.Today -> TodayScreen(checklists, syncLine, open)
                    Page.Account -> Column {
                        PagePath(Area.TODAY, stringResource(R.string.account_open)) { navigation = navigation.openArea(it) }
                        account()
                    }
                    Page.AllChecklists -> ChecklistsScreen(app, checklists, syncLine, open)
                    is Page.OneChecklist -> ChecklistScreen(
                        app = app,
                        // Before the first answer of the database the page is empty; `null` would say that the Checklist is gone.
                        checklist = checklists?.find { it.id == page.id },
                        isLoading = checklists == null,
                        id = page.id,
                        path = { title -> PagePath(Area.CHECKLISTS, title) { navigation = navigation.openArea(it) } },
                        onDeleted = { navigation = navigation.without(page) },
                    )
                }
            }
        }
    }
}

@StringRes
private fun areaName(area: Area) = when (area) {
    Area.TODAY -> R.string.area_today
    Area.CHECKLISTS -> R.string.area_checklists
}

@DrawableRes
private fun areaIcon(area: Area) = when (area) {
    Area.TODAY -> R.drawable.ic_today
    Area.CHECKLISTS -> R.drawable.ic_checklists
}

/** Where a page below the start of an area is. The area is a link. */
@Composable
private fun PagePath(area: Area, title: String, onOpenArea: (Area) -> Unit) {
    Row(
        modifier = Modifier.padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TextButton(onClick = { onOpenArea(area) }) { Text(stringResource(areaName(area))) }
        Text(stringResource(R.string.path_separator))
        Text(title, modifier = Modifier.padding(start = 8.dp), maxLines = 1)
    }
}

@Composable
fun Heading(text: String) {
    Text(text, modifier = Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium)
}

/** What still waits for the Sync, and why. */
@Composable
private fun SyncLine(status: SyncStatus, waitingCount: Int, onSync: () -> Unit) {
    Column(Modifier.padding(bottom = 12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            val text = when {
                waitingCount > 0 -> pluralStringResource(R.plurals.sync_waiting, waitingCount, waitingCount)
                status.isRunning -> stringResource(R.string.sync_running)
                else -> when (status.result) {
                    SyncResult.Done -> stringResource(R.string.sync_done)
                    // A failure has its own text below; without a Session of this User the areas are closed.
                    is SyncResult.Failed, SyncResult.OtherUser, SyncResult.NoSession, null -> ""
                }
            }
            Text(text, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = onSync, enabled = !status.isRunning) { Text(stringResource(R.string.sync_now)) }
        }
        (status.result as? SyncResult.Failed)?.let { FailureText(it.failure) }
    }
}

/** Asks before something is deleted. */
@Composable
fun ConfirmationDialog(text: String, confirmation: String, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        text = { Text(text, style = MaterialTheme.typography.bodyLarge) },
        confirmButton = {
            TextButton(
                onClick = {
                    onConfirm() // first: for some dialogs to dismiss means to forget the input
                    onDismiss()
                },
            ) { Text(confirmation) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
