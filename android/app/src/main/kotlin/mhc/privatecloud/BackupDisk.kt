package mhc.privatecloud

import android.text.format.Formatter
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import mhc.privatecloud.api.models.Backup
import mhc.privatecloud.api.models.BackupDisk
import mhc.privatecloud.api.models.ChosenBackupDisk
import mhc.privatecloud.logic.diskProblem

/** Which USB disk the Backup uses, and the list to choose one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DiskDetails(backup: Backup, actions: BackupActions) {
    val choice = backup.diskChoice
    if (choice == null) {
        if (!backup.diskConfigured) Text(stringResource(R.string.backup_disk_old_core), style = MaterialTheme.typography.bodyMedium)
        return
    }
    var isChanging by rememberSaveable { mutableStateOf(false) }
    val chosen = choice.chosen
    if (chosen != null) ChosenDisk(chosen, isCopied = choice.disks.any { it.id == chosen.id && it.problem != null })
    // A screen reader says when the Pi has answered.
    Column(Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }) {
        if (choice.isPending) {
            InProgress(stringResource(if (backup.isRunning) R.string.backup_disk_waiting else R.string.backup_disk_pending), Modifier)
        }
        backup.diskProblem?.let { Warning(stringResource(diskErrorText(it))) }
    }
    val canChoose = actions.canChange && !choice.isPending
    if (chosen == null || isChanging) {
        if (chosen != null) {
            Text(stringResource(R.string.backup_disk_change_text, diskName(chosen)), style = MaterialTheme.typography.bodyMedium)
        }
        DiskList(choice.disks, chosen?.id, canChoose) { id -> actions.run({ isChanging = false }) { chooseDisk(id) } }
    }
    FlowRow {
        TextButton(onClick = { actions.run { reloadDisks() } }, enabled = canChoose) {
            Text(stringResource(R.string.backup_disk_reload))
        }
        if (chosen != null) {
            TextButton(onClick = { isChanging = !isChanging }) {
                Text(stringResource(if (isChanging) R.string.cancel else R.string.backup_disk_change))
            }
        }
    }
}

@Composable
private fun ChosenDisk(chosen: ChosenBackupDisk, isCopied: Boolean) {
    Text(stringResource(R.string.backup_disk_chosen, diskName(chosen)), style = MaterialTheme.typography.bodyMedium)
    if (!chosen.isConnected) {
        return Warning(stringResource(if (isCopied) R.string.backup_disk_id_not_unique else R.string.backup_disk_not_connected))
    }
    chosen.freeBytes?.let {
        Text(stringResource(R.string.backup_disk_free, sizeText(it)), style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun DiskList(disks: List<BackupDisk>, chosenId: String?, canChoose: Boolean, onChoose: (String) -> Unit) {
    if (disks.isEmpty()) {
        Text(stringResource(R.string.backup_disk_none), style = MaterialTheme.typography.bodyMedium)
        return
    }
    Column(Modifier.selectableGroup()) {
        for (disk in disks) {
            val problem = disk.problem
            val text = stringResource(R.string.backup_disk_entry, disk.name, sizeText(disk.bytes), disk.fileSystem)
            ChoiceRow(
                if (problem == null) text else text + "\n" + stringResource(diskProblemText(problem)),
                isSelected = problem == null && disk.id == chosenId,
                isEnabled = canChoose && problem == null,
                onSelect = { onChoose(disk.id) },
            )
        }
    }
}

/** Without a name the disk was never connected since the choice. */
@Composable
private fun diskName(chosen: ChosenBackupDisk) = chosen.name ?: chosen.id

@Composable
private fun sizeText(bytes: Long): String = Formatter.formatShortFileSize(LocalContext.current, bytes)
