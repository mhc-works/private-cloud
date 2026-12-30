package mhc.privatecloud

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.Checklist
import mhc.privatecloud.logic.ChecklistConflict
import mhc.privatecloud.logic.TextResult

/** Marks a place at which the User has to decide. */
@Composable
fun ConflictIcon(description: String) =
    Icon(painterResource(R.drawable.ic_conflict), contentDescription = description, tint = PrivateCloudColors.warning)

private class Choice(val text: String, val details: List<String> = emptyList(), val decide: suspend () -> TextResult)

/** Shows the versions of one place; the User picks one and confirms. Works without a network. */
@Composable
fun ConflictDialog(app: AppActions, checklist: Checklist, conflict: ChecklistConflict, onDeleted: () -> Unit, onDismiss: () -> Unit) {
    val question = when (conflict) {
        is ChecklistConflict.Texts ->
            stringResource(if (conflict.entryId == null) R.string.conflict_which_title else R.string.conflict_which_text)
        is ChecklistConflict.Deletion -> stringResource(R.string.conflict_keep_or_delete)
        is ChecklistConflict.Contents -> stringResource(R.string.conflict_which_version)
        is ChecklistConflict.Unreadable -> stringResource(R.string.checklist_conflict)
    }
    val explanation = when (conflict) {
        is ChecklistConflict.Texts, is ChecklistConflict.Contents -> stringResource(R.string.checklist_conflict)
        is ChecklistConflict.Deletion -> {
            val entryText = conflict.shown
            if (entryText == null) {
                stringResource(R.string.conflict_checklist_deleted)
            } else {
                stringResource(R.string.conflict_entry_deleted, entryText)
            }
        }
        is ChecklistConflict.Unreadable -> stringResource(R.string.conflict_unreadable)
    }
    val choices = choices(app, checklist, conflict, onDeleted)
    var selectedIndex by rememberSaveable { mutableStateOf<Int?>(null) }
    var isTooLarge by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(question) },
        text = {
            // Lazy: a Checklist that was too large to merge can have thousands of entries.
            LazyColumn(Modifier.selectableGroup()) {
                item { Text(explanation, modifier = Modifier.padding(bottom = 12.dp), style = MaterialTheme.typography.bodyMedium) }
                choices.forEachIndexed { index, choice ->
                    item { ChoiceRow(choice.text, isSelected = index == selectedIndex, onSelect = { selectedIndex = index }) }
                    items(choice.details) {
                        Text(it, modifier = Modifier.padding(start = 36.dp), style = MaterialTheme.typography.bodyMedium)
                    }
                }
                if (isTooLarge) item { Text(stringResource(R.string.text_too_large), color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            if (choices.isEmpty()) {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) }
            } else {
                TextButton(
                    onClick = {
                        val choice = selectedIndex?.let(choices::get) ?: return@TextButton
                        app.scope.launch {
                            when (choice.decide()) {
                                TextResult.SAVED -> onDismiss()
                                TextResult.TOO_LARGE -> isTooLarge = true
                                TextResult.CHANGED_MEANWHILE -> Unit // the caller shows the new versions
                            }
                        }
                    },
                    enabled = selectedIndex != null,
                ) { Text(stringResource(R.string.conflict_apply)) }
            }
        },
        dismissButton = {
            if (choices.isNotEmpty()) TextButton(onClick = onDismiss) { Text(stringResource(R.string.conflict_later)) }
        },
    )
}

@Composable
private fun choices(app: AppActions, checklist: Checklist, conflict: ChecklistConflict, onDeleted: () -> Unit): List<Choice> {
    val checklists = app.checklists
    val id = checklist.id
    return when (conflict) {
        is ChecklistConflict.Texts -> {
            val texts = (listOf(conflict.shown) + conflict.others.map { it.text }).map { text ->
                Choice(text) { checklists.chooseText(id, conflict, text) }
            }
            val all = Choice(stringResource(R.string.conflict_keep_all)) { checklists.keepAllTexts(id, conflict) }
            if (conflict.entryId == null) texts else texts + all
        }
        is ChecklistConflict.Deletion -> {
            val entryId = conflict.entryId
            val delete = if (entryId != null) {
                Choice(stringResource(R.string.delete)) { checklists.deleteEntry(id, entryId, conflict) }
            } else {
                val hasOthers = checklist.conflicts.size > 1
                Choice(
                    stringResource(R.string.delete),
                    details = if (hasOthers) listOf(stringResource(R.string.checklist_delete_versions)) else emptyList(),
                ) {
                    checklists.delete(id, seen = checklist.conflicts)
                    onDeleted()
                    TextResult.SAVED
                }
            }
            listOf(Choice(stringResource(R.string.conflict_keep)) { checklists.keep(id, conflict) }, delete)
        }
        is ChecklistConflict.Contents -> (listOf(conflict.shown) + conflict.others).map { content ->
            Choice(
                content.title,
                details = content.entries.map {
                    if (it.isChecked) stringResource(R.string.conflict_checked, it.text) else it.text
                },
            ) {
                checklists.chooseContent(id, conflict, content.id)
            }
        }
        is ChecklistConflict.Unreadable -> emptyList()
    }
}

@Composable
private fun ChoiceRow(text: String, isSelected: Boolean, onSelect: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .selectable(selected = isSelected, role = Role.RadioButton, onClick = onSelect),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = isSelected, onClick = null)
        Text(text, modifier = Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.bodyLarge)
    }
}
