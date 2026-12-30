package mhc.privatecloud.logic

import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive

/** A place of a Checklist at which the User has to decide. The Core keeps all versions until then. */
sealed interface ChecklistConflict {
    /** `null` for the title and the whole Checklist. */
    val entryId: String?

    /** What the User sees with this Conflict and therefore decides on. */
    val versionIds: Set<String>

    /** Devices wrote different texts for the title or an entry. */
    data class Texts(override val entryId: String?, val shown: String, val others: List<Text>) : ChecklistConflict {
        override val versionIds get() = others.mapTo(mutableSetOf()) { it.id }
    }

    /** One device deleted what another one changed: an entry or the whole Checklist. */
    data class Deletion(override val entryId: String?, override val versionIds: Set<String>) : ChecklistConflict

    /** The Core could not merge the Checklist, for example because it would become too large. */
    data class Contents(val shown: Content, val others: List<Content>) : ChecklistConflict {
        override val entryId get() = null
        override val versionIds get() = others.mapNotNullTo(mutableSetOf()) { it.id }
    }

    /** Only a newer version of the App can show the versions. */
    data class Unreadable(override val entryId: String?, override val versionIds: Set<String>) : ChecklistConflict

    data class Text(val id: String, val text: String)

    /** [id] is `null` for what the Checklist shows. */
    data class Content(val id: String?, val title: String, val entries: List<ChecklistEntry>)
}

/**
 * The open Conflicts of a Checklist, those of the title and the whole Checklist first. The texts of an entry come before its
 * deletion, so that the User knows them before deleting. [content] is `null` if this version of the App cannot read it.
 */
internal fun checklistConflicts(content: ChecklistContent?, versions: List<LocalConflictVersion>): List<ChecklistConflict> {
    val entries = content?.entries.orEmpty().associateBy { it.id }
    return versions
        // If the User already deleted an entry on this device, the Core asks again if necessary.
        .filter { content == null || it.entryId == null || it.entryId in entries }
        .sortedWith(compareBy({ it.entryId != null }, { it.field == null }, { it.content == null }, { it.number }))
        .groupBy { Triple(it.entryId, it.field, it.content == null) }
        .map { (place, ofPlace) ->
            val (entryId, field, isDeletion) = place
            val versionIds = ofPlace.mapTo(mutableSetOf()) { it.id }
            val conflict = when {
                entryId != null && content == null -> null
                field == null && isDeletion -> ChecklistConflict.Deletion(entryId, versionIds)
                field == null && entryId == null -> contents(content, ofPlace)
                field == ChecklistContent.TITLE && entryId == null -> texts(entryId, content?.title, ofPlace)
                field == ChecklistContent.TEXT && entryId != null -> texts(entryId, entries[entryId]?.text, ofPlace)
                else -> null
            }
            // An unreadable Checklist shows no entries, so this belongs to the whole of it.
            conflict ?: ChecklistConflict.Unreadable(entryId.takeIf { content != null }, versionIds)
        }
}

private fun texts(entryId: String?, shown: String?, versions: List<LocalConflictVersion>): ChecklistConflict? {
    val others = versions.map { ChecklistConflict.Text(it.id, it.text() ?: return null) }
    return ChecklistConflict.Texts(entryId, shown ?: return null, others)
}

/** `null` if it is not a text. */
private fun LocalConflictVersion.text(): String? = try {
    content?.let { Json.parseToJsonElement(it) as? JsonPrimitive }?.takeIf { it.isString }?.content
} catch (e: SerializationException) {
    null
}

private fun contents(shown: ChecklistContent?, versions: List<LocalConflictVersion>): ChecklistConflict? {
    val others = versions.map { version ->
        val content = version.content?.let { ChecklistContent.parse(version.encoding, it) } ?: return null
        ChecklistConflict.Content(version.id, content.title, content.entries)
    }
    return ChecklistConflict.Contents(ChecklistConflict.Content(null, shown?.title ?: return null, shown.entries), others)
}
