package mhc.privatecloud

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import mhc.privatecloud.logic.Area
import mhc.privatecloud.logic.Navigation
import mhc.privatecloud.logic.Page
import mhc.privatecloud.logic.SyncStatus

/** The areas of the Superapp with the navigation bar, which stays visible on every page (docs/design.md, Navigation). */
@Composable
fun Areas(
    app: AppActions,
    status: SyncStatus,
    waitingCount: Int,
    account: @Composable (onOpenBackup: () -> Unit) -> Unit,
    backup: @Composable () -> Unit,
) {
    var navigation by rememberSaveable(
        stateSaver = listSaver<Navigation, String>(save = { it.save() }, restore = { Navigation.restore(it) }),
    ) { mutableStateOf(Navigation()) }
    val pageStates = rememberSaveableStateHolder()
    val checklists by remember { app.checklists.all }.collectAsState(initial = null)
    val syncIcon = @Composable { SyncStatusIcon(status, waitingCount, onSync = app.sync::request) }
    val open = { page: Page -> navigation = navigation.open(page) }
    val openArea = { area: Area -> navigation = navigation.openArea(area) }
    val isBackupRequested by app.isBackupRequested.collectAsState()
    LaunchedEffect(isBackupRequested) {
        if (isBackupRequested) {
            open(Page.Backup)
            app.isBackupRequested.value = false
        }
    }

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
                    Page.Today -> TodayScreen(checklists, syncIcon, open)
                    Page.Account -> Column {
                        PagePath(Area.TODAY, stringResource(R.string.account_title), openArea)
                        account { open(Page.Backup) }
                    }
                    Page.Backup -> Column {
                        PagePath(Area.TODAY, stringResource(R.string.backup_title), openArea) {
                            PathLink(stringResource(R.string.account_title)) { open(Page.Account) }
                        }
                        backup()
                    }
                    Page.AllChecklists -> ChecklistsScreen(app, checklists, syncIcon, open)
                    is Page.OneChecklist -> ChecklistScreen(
                        app = app,
                        // Before the first answer of the database the page is empty; `null` would say that the Checklist is gone.
                        checklist = checklists?.find { it.id == page.id },
                        isLoading = checklists == null,
                        id = page.id,
                        path = { title -> PagePath(Area.CHECKLISTS, title, openArea) },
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

/** Where a page below the start of an area is. The area and the pages [between] are links. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PagePath(area: Area, title: String, onOpenArea: (Area) -> Unit, between: @Composable () -> Unit = {}) {
    FlowRow(
        modifier = Modifier.padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        PathLink(stringResource(areaName(area))) { onOpenArea(area) }
        between()
        Text(title, modifier = Modifier.align(Alignment.CenterVertically).padding(start = 8.dp), maxLines = 1)
    }
}

@Composable
private fun PathLink(name: String, onOpen: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextButton(onClick = onOpen) { Text(name) }
        Text(stringResource(R.string.path_separator))
    }
}

/** The heading at the start of an area, with the state of the Sync at the edge, on Today also the way to the account. */
@Composable
fun AreaHeading(text: String, icons: @Composable () -> Unit) {
    Row(Modifier.padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { Heading(text) }
        icons()
    }
}

@Composable
fun Heading(text: String) {
    Text(text, modifier = Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium)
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
