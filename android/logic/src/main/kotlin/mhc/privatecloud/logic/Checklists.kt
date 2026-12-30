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
    /** Two devices changed the same place. The Core keeps all versions. */
    val hasConflict: Boolean = false,
    /** `false`: a newer version of the App wrote it. The User can only delete it. */
    val isReadable: Boolean = true,
)

/** What became of a text that the User typed. */
enum class TextResult {
    SAVED,

    /** The Sync brought another text while the User was typing. Nothing was saved. */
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

    suspend fun delete(id: String) {
        items.change(id) { it.copy(deleted = true) }
        onChange()
    }

    private suspend fun change(id: String, change: (ChecklistContent) -> ChecklistContent?): TextResult {
        var result = TextResult.CHANGED_MEANWHILE
        items.change(id) { item ->
            if (item.deleted) return@change null
            val changed = ChecklistContent.parse(item.encoding, item.content)?.let(change)?.toString() ?: return@change null
            val size = changed.toByteArray().size
            if (size > MAXIMUM_CONTENT_BYTES && size > item.content.toByteArray().size) {
                result = TextResult.TOO_LARGE
                return@change null
            }
            result = TextResult.SAVED
            item.copy(content = changed)
        }
        if (result == TextResult.SAVED) onChange()
        return result
    }

    private companion object {
        const val MODULE = "checklists"
        const val ITEM_TYPE = "checklist"

        fun newEntryId() = UUID.randomUUID().toString()

        fun checklist(listed: ListedItem): Checklist {
            val item = listed.item
            val content = ChecklistContent.parse(item.encoding, item.content)
            return Checklist(
                id = item.id,
                title = content?.title.orEmpty(),
                entries = content?.entries.orEmpty(),
                isWaiting = listed.isWaiting,
                hasConflict = item.hasConflict,
                isReadable = content != null,
            )
        }
    }
}
