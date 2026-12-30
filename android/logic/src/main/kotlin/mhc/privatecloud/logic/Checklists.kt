package mhc.privatecloud.logic

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import java.util.UUID

/** A Checklist as the user interface shows it. */
data class Checklist(
    val id: String,
    val title: String,
    val entries: List<ChecklistEntry>,
    /** The Core does not have the latest change yet. */
    val isWaiting: Boolean = false,
    /** Where the User has to decide between the versions of several devices. */
    val conflicts: List<ChecklistConflict> = emptyList(),
    /** `false`: a newer version of the App wrote it. The User can only delete it. */
    val isReadable: Boolean = true,
) {
    /** The next decision at an entry; `null` as [entryId] means the title and the whole Checklist. */
    fun conflictAt(entryId: String?): ChecklistConflict? = conflicts.find { it.entryId == entryId }
}

/** What became of a text that the User typed, or of a decision. */
enum class TextResult {
    SAVED,

    /** The Sync brought something else before the User was done. Nothing was saved. */
    CHANGED_MEANWHILE,

    /** The Checklist would be larger than the Core allows. Nothing was saved. */
    TOO_LARGE,
}

/** The Module Checklists on this device. Every change applies at once and waits for the Sync; [onChange] asks for one. */
class Checklists(private val items: LocalItems, private val onChange: () -> Unit) {
    /** All Checklists, the one edited last first. */
    val all: Flow<List<Checklist>> = items.listed(MODULE, ITEM_TYPE).map { it.map(::checklist) }.flowOn(Dispatchers.Default)

    /** Returns the ID; `null` if the title is larger than the Core allows, or if the User just signed out. */
    suspend fun create(title: String): String? {
        val content = ChecklistContent.empty(title.trim()).toString()
        if (content.toByteArray().size > MAXIMUM_CONTENT_BYTES) return null
        return items.create(MODULE, ITEM_TYPE, ChecklistContent.ENCODING, content).also { onChange() }
    }

    /** [seen] is the title that the User changed. */
    suspend fun rename(id: String, seen: String, title: String): TextResult = change(id) { content ->
        if (content.title == seen) content.withTitle(title.trim()) else null
    }

    suspend fun addEntry(id: String, text: String): TextResult = change(id) { it.withEntry(newEntryId(), text.trim(), items.now()) }

    /** [seen] is the text that the User changed. If another device deleted the entry meanwhile, the text becomes a new one. */
    suspend fun changeText(id: String, entryId: String, seen: String, text: String): TextResult = change(id) { content ->
        when (content.entries.find { it.id == entryId }?.text) {
            seen -> content.withText(entryId, text.trim())
            null -> content.withEntry(newEntryId(), text.trim(), items.now())
            else -> null
        }
    }

    suspend fun setChecked(id: String, entryId: String, isChecked: Boolean) {
        change(id) { it.withChecked(entryId, isChecked, items.now()) }
    }

    suspend fun move(id: String, entryId: String, steps: Int) {
        change(id) { it.moved(entryId, steps, items.now()) }
    }

    suspend fun deleteEntry(id: String, entryId: String) {
        change(id) { it.without(entryId) }
    }

    suspend fun resetChecks(id: String) {
        change(id) { it.withoutChecks(items.now()) }
    }

    /** Also decides the [seen] Conflicts: their versions go with the Checklist. */
    suspend fun delete(id: String, seen: List<ChecklistConflict>) {
        update(id, seen.flatMapTo(mutableSetOf()) { it.versionIds }) { item, _ -> item.copy(deleted = true) }
    }

    // --- Decisions. A decision on a Conflict that changed since the User saw it is not saved. ---

    /** [text] is one of the texts of the [conflict]. */
    suspend fun chooseText(id: String, conflict: ChecklistConflict.Texts, text: String): TextResult = decideContent(id, conflict) {
        if (conflict.entryId == null) it.withTitle(text) else it.withText(conflict.entryId, text)
    }

    /** Keeps the shown text of an entry; each other one becomes an entry below it. */
    suspend fun keepAllTexts(id: String, conflict: ChecklistConflict.Texts): TextResult = decideContent(id, conflict) { content ->
        val shownIndex = content.entries.indexOfFirst { it.id == conflict.entryId }
        conflict.others.foldIndexed(content) { otherIndex, changed, other ->
            // With the ID of the version two devices that both keep all texts create the same entry, not two.
            val entryId = if (changed.entries.any { it.id == other.id }) newEntryId() else other.id
            val lastIndex = changed.entries.size // of the new entry, before it moves up
            changed.withEntry(entryId, other.text, items.now()).moved(entryId, shownIndex + 1 + otherIndex - lastIndex, items.now())
        }
    }

    suspend fun keep(id: String, conflict: ChecklistConflict.Deletion): TextResult = decide(id, conflict) { item, _ -> item }

    suspend fun deleteEntry(id: String, entryId: String, conflict: ChecklistConflict.Deletion): TextResult =
        decideContent(id, conflict) { it.without(entryId) }

    /** `null` as [versionId] keeps the shown content. */
    suspend fun chooseContent(id: String, conflict: ChecklistConflict.Contents, versionId: String?): TextResult =
        decide(id, conflict) { item, versions ->
            val chosen = versions.find { it.id == versionId }
            when {
                versionId == null -> item
                chosen?.content == null -> null
                else -> item.copy(encoding = chosen.encoding, content = chosen.content)
            }
        }

    private suspend fun decideContent(id: String, conflict: ChecklistConflict, change: (ChecklistContent) -> ChecklistContent) =
        decide(id, conflict) { item, _ ->
            item.withContent(change)
        }

    private suspend fun decide(
        id: String,
        conflict: ChecklistConflict,
        change: (LocalItem, List<LocalConflictVersion>) -> LocalItem?,
    ): TextResult = update(id, conflict.versionIds) { item, versions ->
        val content = ChecklistContent.parse(item.encoding, item.content)
        if (conflict in checklistConflicts(content, versions)) change(item, versions) else null
    }

    private suspend fun change(id: String, change: (ChecklistContent) -> ChecklistContent?): TextResult = update(id) { item, _ ->
        item.withContent(change)
    }

    /** `null` from [change] means that the Sync brought something else meanwhile. */
    private suspend fun update(
        id: String,
        decidedVersionIds: Set<String> = emptySet(),
        change: (LocalItem, List<LocalConflictVersion>) -> LocalItem?,
    ): TextResult {
        var result = TextResult.CHANGED_MEANWHILE
        items.change(id, decidedVersionIds) { item, versions ->
            val changed = (if (item.deleted) null else change(item, versions)) ?: return@change null
            val size = changed.content.toByteArray().size
            if (size > MAXIMUM_CONTENT_BYTES && size > item.content.toByteArray().size) {
                result = TextResult.TOO_LARGE
                return@change null
            }
            result = TextResult.SAVED
            changed
        }
        if (result == TextResult.SAVED) onChange()
        return result
    }

    private companion object {
        const val MODULE = "checklists"
        const val ITEM_TYPE = "checklist"

        fun LocalItem.withContent(change: (ChecklistContent) -> ChecklistContent?): LocalItem? =
            ChecklistContent.parse(encoding, content)?.let(change)?.let { copy(content = it.toString()) }

        fun newEntryId() = UUID.randomUUID().toString()

        fun checklist(listed: ListedItem): Checklist {
            val item = listed.item
            val content = ChecklistContent.parse(item.encoding, item.content)
            return Checklist(
                id = item.id,
                title = content?.title.orEmpty(),
                entries = content?.entries.orEmpty(),
                isWaiting = listed.isWaiting,
                conflicts = checklistConflicts(content, listed.conflictVersions),
                isReadable = content != null,
            )
        }
    }
}
