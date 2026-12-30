package mhc.privatecloud

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.Checklist
import mhc.privatecloud.logic.ChecklistEntry
import mhc.privatecloud.logic.TextResult

private val sentences = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done)

/** Opacity of a checked entry. It keeps the contrast of WCAG AA (4.5:1) in light and dark. */
private const val CHECKED_ENTRY_ALPHA = 0.65f

/** One Checklist. `checklist` is `null` if it does not exist any more, or while the database [isLoading]. */
@Composable
fun ChecklistScreen(
    app: AppActions,
    checklist: Checklist?,
    isLoading: Boolean,
    id: String,
    path: @Composable (title: String) -> Unit,
    onDeleted: () -> Unit,
) {
    var isReordering by rememberSaveable { mutableStateOf(false) }
    var isRenaming by rememberSaveable { mutableStateOf(false) }
    var isAskingToReset by rememberSaveable { mutableStateOf(false) }
    var isAskingToDelete by rememberSaveable { mutableStateOf(false) }
    var editedEntryId by rememberSaveable { mutableStateOf<String?>(null) }
    var isDeciding by rememberSaveable { mutableStateOf(false) }
    var decidingEntryId by rememberSaveable { mutableStateOf<String?>(null) } // `null`: the title or the whole Checklist
    val decideOn = { entryId: String? ->
        decidingEntryId = entryId
        isDeciding = true
    }
    val change = { action: suspend () -> Unit -> app.scope.launch { action() } }

    Column(Modifier.fillMaxSize()) {
        path(checklist?.title.orEmpty())
        if (checklist == null) {
            if (!isLoading) {
                Text(
                    stringResource(R.string.checklist_missing),
                    modifier = Modifier.padding(24.dp),
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
            return@Column
        }

        val (checkedEntries, openEntries) = checklist.entries.partition { it.isChecked }
        val listState = rememberLazyListState()
        val checkedIds = checkedEntries.map { it.id }.toSet()
        var shownCheckedIds by remember { mutableStateOf(checkedIds) }
        // The list keeps its topmost visible entry in place. If that entry moves to the other part, the list would scroll there.
        SideEffect {
            val topmostKey = listState.layoutInfo.visibleItemsInfo.find { it.index == listState.firstVisibleItemIndex }?.key
            if ((topmostKey in checkedIds) != (topmostKey in shownCheckedIds)) {
                listState.requestScrollToItem(listState.firstVisibleItemIndex, listState.firstVisibleItemScrollOffset)
            }
            shownCheckedIds = checkedIds
        }
        LazyColumn(modifier = Modifier.weight(1f), state = listState, contentPadding = PaddingValues(24.dp)) {
            item {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { Heading(checklist.title) }
                    if (checklist.conflictAt(entryId = null) != null) {
                        IconButton(onClick = { decideOn(null) }) { ConflictIcon(stringResource(R.string.item_conflict)) }
                    } else {
                        ItemStateIcon(checklist.isWaiting)
                    }
                    if (isReordering) {
                        Button(onClick = { isReordering = false }) { Text(stringResource(R.string.checklist_reorder_done)) }
                    } else {
                        ChecklistMenu(
                            canChange = checklist.isReadable,
                            onRename = { isRenaming = true },
                            onReorder = { isReordering = true },
                            onReset = { isAskingToReset = true },
                            onDelete = { isAskingToDelete = true },
                        )
                    }
                }
            }
            if (!checklist.isReadable) {
                item { Text(stringResource(R.string.checklist_unreadable), style = MaterialTheme.typography.bodyLarge) }
            } else if (checklist.entries.isEmpty()) {
                item { Text(stringResource(R.string.checklist_no_entries), style = MaterialTheme.typography.bodyLarge) }
            }
            fun entryRows(entries: List<ChecklistEntry>) = items(entries, key = { it.id }) { entry ->
                EntryRow(
                    entry = entry,
                    isReordering = isReordering,
                    hasConflict = checklist.conflictAt(entry.id) != null,
                    isFirst = entry == checklist.entries.first(),
                    isLast = entry == checklist.entries.last(),
                    onCheck = { isChecked -> change { app.checklists.setChecked(id, entry.id, isChecked) } },
                    onMove = { steps -> change { app.checklists.move(id, entry.id, steps) } },
                    onEdit = { editedEntryId = entry.id },
                    onDecide = { decideOn(entry.id) },
                    modifier = Modifier.animateItem(),
                )
            }
            if (isReordering) {
                // The stored order: an entry returns to its place there when the User removes its check mark.
                entryRows(checklist.entries)
            } else {
                entryRows(openEntries)
                if (checkedEntries.isNotEmpty()) {
                    // The key is no string, so it never equals the ID of an entry.
                    item(key = R.string.checklist_checked_entries) { CheckedEntriesHeading(Modifier.animateItem()) }
                }
                entryRows(checkedEntries)
            }
        }
        if (checklist.isReadable && !isReordering) NewEntryField(app, id)
    }
    if (checklist == null) return

    if (isRenaming) {
        TextDialog(
            app = app,
            title = stringResource(R.string.checklist_rename),
            label = stringResource(R.string.checklist_title),
            current = checklist.title,
            onSave = { seen, title -> app.checklists.rename(id, seen, title) },
            onDismiss = { isRenaming = false },
        )
    }
    editedEntryId?.let { entryId ->
        TextDialog(
            app = app,
            title = stringResource(R.string.entry_edit),
            label = stringResource(R.string.entry_text),
            // If another device deletes the entry meanwhile, the typed text stays and becomes a new entry.
            current = checklist.entries.find { it.id == entryId }?.text.orEmpty(),
            onSave = { seen, text -> app.checklists.changeText(id, entryId, seen, text) },
            onDismiss = { editedEntryId = null },
            onDelete = { change { app.checklists.deleteEntry(id, entryId) } },
        )
    }
    if (isDeciding) {
        val conflict = checklist.conflictAt(decidingEntryId)
        if (conflict == null) {
            // Another device decided meanwhile.
            LaunchedEffect(Unit) { isDeciding = false }
        } else {
            // Other versions are another question.
            key(conflict) { ConflictDialog(app, checklist, conflict, onDeleted, onDismiss = { isDeciding = false }) }
        }
    }
    if (isAskingToReset) {
        ConfirmationDialog(
            text = stringResource(R.string.checklist_reset_question),
            confirmation = stringResource(R.string.checklist_reset_confirm),
            onConfirm = { change { app.checklists.resetChecks(id) } },
            onDismiss = { isAskingToReset = false },
        )
    }
    if (isAskingToDelete) {
        ConfirmationDialog(
            text = listOfNotNull(
                if (checklist.isReadable) {
                    stringResource(R.string.checklist_delete_question, checklist.title)
                } else {
                    stringResource(R.string.checklist_delete_unreadable_question)
                },
                if (checklist.conflicts.isNotEmpty()) stringResource(R.string.checklist_delete_versions) else null,
            ).joinToString(" "),
            confirmation = stringResource(R.string.delete),
            onConfirm = {
                change { app.checklists.delete(id, seen = checklist.conflicts) }
                onDeleted()
            },
            onDismiss = { isAskingToDelete = false },
        )
    }
}

@Composable
private fun ChecklistMenu(canChange: Boolean, onRename: () -> Unit, onReorder: () -> Unit, onReset: () -> Unit, onDelete: () -> Unit) {
    var isOpen by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { isOpen = true }) { Text(stringResource(R.string.checklist_more)) }
        DropdownMenu(expanded = isOpen, onDismissRequest = { isOpen = false }) {
            val changes = listOf(
                R.string.checklist_rename to onRename,
                R.string.checklist_reorder to onReorder,
                R.string.checklist_reset to onReset,
            )
            for ((text, onClick) in (if (canChange) changes else emptyList()) + (R.string.checklist_delete to onDelete)) {
                DropdownMenuItem(
                    text = { Text(stringResource(text)) },
                    onClick = {
                        isOpen = false
                        onClick()
                    },
                )
            }
        }
    }
}

@Composable
private fun CheckedEntriesHeading(modifier: Modifier) {
    Text(
        stringResource(R.string.checklist_checked_entries),
        modifier = modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.titleSmall,
    )
}

/**
 * A tap on the row checks the entry. While reordering, arrows replace the button for editing; they work with TalkBack too.
 * An entry with a Conflict has the button for the decision instead: until then nobody can edit or delete it.
 */
@Composable
private fun EntryRow(
    entry: ChecklistEntry,
    isReordering: Boolean,
    hasConflict: Boolean,
    isFirst: Boolean,
    isLast: Boolean,
    onCheck: (Boolean) -> Unit,
    onMove: (steps: Int) -> Unit,
    onEdit: () -> Unit,
    onDecide: () -> Unit,
    modifier: Modifier,
) {
    val checkedColor = MaterialTheme.colorScheme.onSurface.copy(alpha = CHECKED_ENTRY_ALPHA)
    Row(modifier = modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            modifier = Modifier
                .weight(1f)
                .heightIn(min = 48.dp)
                .toggleable(value = entry.isChecked, role = Role.Checkbox, onValueChange = onCheck),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(
                checked = entry.isChecked,
                onCheckedChange = null,
                colors = CheckboxDefaults.colors(checkedColor = checkedColor),
            )
            Text(
                entry.text,
                modifier = Modifier.padding(vertical = 8.dp),
                color = if (entry.isChecked) checkedColor else Color.Unspecified,
                textDecoration = if (entry.isChecked) TextDecoration.LineThrough else null,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        if (isReordering) {
            IconButton(onClick = { onMove(-1) }, enabled = !isFirst) {
                Icon(painterResource(R.drawable.ic_move_up), stringResource(R.string.entry_move_up, entry.text))
            }
            IconButton(onClick = { onMove(1) }, enabled = !isLast) {
                Icon(painterResource(R.drawable.ic_move_down), stringResource(R.string.entry_move_down, entry.text))
            }
        } else if (hasConflict) {
            IconButton(onClick = onDecide) { ConflictIcon(stringResource(R.string.entry_conflict, entry.text)) }
        } else {
            IconButton(onClick = onEdit) {
                Icon(painterResource(R.drawable.ic_edit), stringResource(R.string.entry_edit_named, entry.text))
            }
        }
    }
}

/** Stays open after an entry, so that the User can type the next one. */
@Composable
private fun NewEntryField(app: AppActions, id: String) {
    var text by rememberSaveable { mutableStateOf("") }
    var isTooLarge by remember { mutableStateOf(false) }
    val add = {
        val typed = text
        if (typed.isNotBlank()) {
            text = ""
            app.scope.launch {
                isTooLarge = app.checklists.addEntry(id, typed) == TextResult.TOO_LARGE
                if (isTooLarge) text = typed
            }
        }
    }
    Row(
        modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
            value = text,
            onValueChange = {
                text = it
                isTooLarge = false
            },
            modifier = Modifier.weight(1f),
            singleLine = true,
            isError = isTooLarge,
            supportingText = if (isTooLarge) ({ Text(stringResource(R.string.text_too_large)) }) else null,
            keyboardOptions = sentences,
            keyboardActions = KeyboardActions(onDone = { add() }),
            label = { Text(stringResource(R.string.entry_new)) },
        )
        Button(onClick = add, enabled = text.isNotBlank()) { Text(stringResource(R.string.entry_add)) }
    }
}

/**
 * Changes one text. `current` follows the Sync. [onSave] gets the text that the User saw, and the new one; if another
 * device changed it meanwhile, the dialog says so and stays open.
 */
@Composable
fun TextDialog(
    app: AppActions,
    title: String,
    label: String,
    current: String,
    onSave: suspend (seen: String, text: String) -> TextResult,
    onDismiss: () -> Unit,
    onDelete: (() -> Unit)? = null,
) {
    val seenAtStart by rememberSaveable { mutableStateOf(current) }
    var text by rememberSaveable { mutableStateOf(current) }
    var problem by rememberSaveable { mutableStateOf<TextResult?>(null) }
    var isSaving by remember { mutableStateOf(false) }
    // After the hint the User sees the other text, so the next attempt may replace it.
    val seen = if (problem == TextResult.CHANGED_MEANWHILE) current else seenAtStart
    val save = {
        if (text.isNotBlank() && !isSaving) {
            isSaving = true
            app.scope.launch {
                val result = onSave(seen, text)
                isSaving = false
                if (result == TextResult.SAVED) onDismiss() else problem = result
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                modifier = Modifier.fillMaxWidth(),
                isError = problem != null,
                supportingText = {
                    when (problem) {
                        TextResult.CHANGED_MEANWHILE -> Text(stringResource(R.string.text_changed_meanwhile, current))
                        TextResult.TOO_LARGE -> Text(stringResource(R.string.text_too_large))
                        TextResult.SAVED, null -> Unit
                    }
                },
                keyboardOptions = sentences,
                keyboardActions = KeyboardActions(onDone = { save() }),
                label = { Text(label) },
            )
        },
        confirmButton = {
            TextButton(onClick = save, enabled = text.isNotBlank() && !isSaving) { Text(stringResource(R.string.save)) }
        },
        dismissButton = {
            if (onDelete != null) {
                TextButton(
                    onClick = {
                        onDismiss()
                        onDelete()
                    },
                ) { Text(stringResource(R.string.delete)) }
            }
            TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
        },
    )
}
