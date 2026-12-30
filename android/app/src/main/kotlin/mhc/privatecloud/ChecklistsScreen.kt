package mhc.privatecloud

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import mhc.privatecloud.logic.Checklist
import mhc.privatecloud.logic.Page
import mhc.privatecloud.logic.TextResult
import java.text.Collator

/** The start of the area Checklists: all of them by title. `checklists` is `null` until the database has answered. */
@Composable
fun ChecklistsScreen(app: AppActions, checklists: List<Checklist>?, syncIcon: @Composable () -> Unit, onOpen: (Page) -> Unit) {
    var isCreating by rememberSaveable { mutableStateOf(false) }
    val sorted = remember(checklists) { checklists?.sortedWith(compareBy(Collator.getInstance()) { it.title }) }

    LazyColumn(contentPadding = PaddingValues(24.dp)) {
        item { AreaHeading(stringResource(R.string.area_checklists), syncIcon) }
        item { Button(onClick = { isCreating = true }) { Text(stringResource(R.string.checklist_new)) } }
        if (sorted?.isEmpty() == true) {
            item {
                Text(
                    stringResource(R.string.checklists_empty),
                    modifier = Modifier.padding(vertical = 12.dp),
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
        }
        items(sorted.orEmpty(), key = { it.id }) { ChecklistRow(it, onOpen) }
    }
    if (isCreating) {
        TextDialog(
            app = app,
            title = stringResource(R.string.checklist_new),
            label = stringResource(R.string.checklist_title),
            current = "",
            onSave = { _, title ->
                val id = app.checklists.create(title)
                if (id != null) onOpen(Page.OneChecklist(id))
                if (id != null) TextResult.SAVED else TextResult.TOO_LARGE
            },
            onDismiss = { isCreating = false },
        )
    }
}

/** A Checklist in a list; a tap opens it. */
@Composable
fun ChecklistRow(checklist: Checklist, onOpen: (Page) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onOpen(Page.OneChecklist(checklist.id)) }
            .heightIn(min = 48.dp)
            .padding(vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            if (!checklist.isReadable) {
                Text(stringResource(R.string.checklist_unreadable), style = MaterialTheme.typography.bodyLarge)
            } else {
                Text(checklist.title, style = MaterialTheme.typography.titleMedium)
                val checkedCount = checklist.entries.count { it.isChecked }
                Text(
                    stringResource(R.string.checklist_progress, checkedCount, checklist.entries.size),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
        // As wide as the button of the Sync in the heading, so that the icons are below each other.
        Box(Modifier.width(48.dp), contentAlignment = Alignment.Center) {
            ItemStateIcon(checklist.isWaiting, hasConflict = checklist.conflicts.isNotEmpty())
        }
    }
}
