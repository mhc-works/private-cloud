package mhc.privatecloud

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import mhc.privatecloud.logic.SyncResult
import mhc.privatecloud.logic.SyncStatus
import mhc.privatecloud.logic.SyncSummary

/** The state of the Sync as a small cloud: the color and also the sign in it change. A tap explains it. */
@Composable
fun SyncStatusIcon(status: SyncStatus, waitingCount: Int, onSync: () -> Unit) {
    var isExplaining by rememberSaveable { mutableStateOf(false) }
    val summary = status.summary(waitingCount)
    val icon = when (summary) {
        SyncSummary.DONE -> R.drawable.ic_sync_done
        SyncSummary.WAITING, SyncSummary.OFFLINE -> R.drawable.ic_sync_waiting
        SyncSummary.PROBLEM -> R.drawable.ic_sync_problem
    }
    val color = when (summary) {
        SyncSummary.DONE -> PrivateCloudColors.ok
        SyncSummary.WAITING, SyncSummary.OFFLINE -> PrivateCloudColors.warning
        SyncSummary.PROBLEM -> MaterialTheme.colorScheme.error
    }
    val summaryText = when (summary) {
        SyncSummary.DONE -> stringResource(R.string.sync_done)
        SyncSummary.WAITING -> stringResource(if (status.isRunning) R.string.sync_running else R.string.checklist_waiting)
        SyncSummary.OFFLINE -> stringResource(R.string.sync_offline)
        SyncSummary.PROBLEM -> stringResource(R.string.sync_problem)
    }

    IconButton(onClick = { isExplaining = true }) { Icon(painterResource(icon), contentDescription = summaryText, tint = color) }
    if (isExplaining) {
        AlertDialog(
            onDismissRequest = { isExplaining = false },
            title = { Text(summaryText) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (waitingCount > 0) {
                        Text(
                            pluralStringResource(R.plurals.sync_waiting, waitingCount, waitingCount),
                            style = MaterialTheme.typography.bodyLarge,
                        )
                    }
                    (status.result as? SyncResult.Failed)?.let {
                        // Without a connection the App works as usual, so this is no error.
                        val textColor = if (summary == SyncSummary.PROBLEM) MaterialTheme.colorScheme.error else LocalContentColor.current
                        FailureText(it.failure, textColor)
                    }
                    Text(stringResource(R.string.sync_automatic), style = MaterialTheme.typography.bodyMedium)
                }
            },
            confirmButton = { TextButton(onClick = { isExplaining = false }) { Text(stringResource(R.string.close)) } },
            dismissButton = {
                TextButton(onClick = onSync, enabled = !status.isRunning) {
                    Text(stringResource(if (status.isRunning) R.string.sync_running else R.string.sync_now))
                }
            },
        )
    }
}
