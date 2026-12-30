package mhc.privatecloud.logic

import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.longOrNull

/** An entry of a Checklist. */
data class ChecklistEntry(val id: String, val text: String, val isChecked: Boolean)

/**
 * The content of a Checklist (format: `PushedRevision.content` in the contract). A change returns a new content and keeps
 * every field that this version of the App does not know.
 */
internal class ChecklistContent private constructor(private val json: JsonObject) {
    val title: String get() = json.text(TITLE)

    private val sortedEntries = json.entries().sortedWith(compareBy({ it.position }, { it.text(ID) }))
    val entries: List<ChecklistEntry> get() = sortedEntries.map { ChecklistEntry(it.text(ID), it.text(TEXT), it.isChecked) }

    override fun toString() = json.toString()

    fun withTitle(title: String) = ChecklistContent(json.with(TITLE, JsonPrimitive(title)))

    /** Adds an entry at the end. */
    fun withEntry(id: String, text: String, now: Long): ChecklistContent {
        val position = (sortedEntries.lastOrNull()?.position ?: 0.0) + 1
        val entry = JsonObject(mapOf(ID to JsonPrimitive(id), TEXT to JsonPrimitive(text)))
            .withVolatile(CHECKED, JsonPrimitive(false), now)
            .withVolatile(POSITION, JsonPrimitive(position), now)
        return withEntries(json.entries() + entry)
    }

    fun withText(entryId: String, text: String) = changeEntry(entryId) { it.with(TEXT, JsonPrimitive(text)) }

    fun withChecked(entryId: String, isChecked: Boolean, now: Long) =
        changeEntry(entryId) { it.withVolatile(CHECKED, JsonPrimitive(isChecked), now) }

    /** One change of every check mark, with the same time. */
    fun withoutChecks(now: Long): ChecklistContent {
        val changedAt = sortedEntries.maxOfOrNull { it.timeOfChange(CHECKED, now) } ?: now
        return withEntries(json.entries().map { it.withVolatile(CHECKED, JsonPrimitive(false), changedAt) })
    }

    fun without(entryId: String) = withEntries(json.entries().filterNot { it.text(ID) == entryId })

    /** Moves an entry by [steps] places. Only this entry changes, as long as there is a number between its new neighbors. */
    fun moved(entryId: String, steps: Int, now: Long): ChecklistContent {
        val from = sortedEntries.indexOfFirst { it.text(ID) == entryId }
        val to = (from + steps).coerceIn(sortedEntries.indices.takeIf { from >= 0 } ?: return this)
        if (to == from) return this
        val others = sortedEntries.filterIndexed { index, _ -> index != from }
        val before = others.getOrNull(to - 1)?.position
        val after = others.getOrNull(to)?.position
        val position = if (before == null) {
            after!! - 1
        } else if (after == null) {
            before + 1
        } else {
            (before + after) / 2
        }
        if ((before == null || before < position) && (after == null || position < after)) {
            return changeEntry(entryId) { it.withVolatile(POSITION, JsonPrimitive(position), now) }
        }
        val inNewOrder = others.toMutableList().apply { add(to, sortedEntries[from]) }
        return withEntries(inNewOrder.mapIndexed { index, entry -> entry.withVolatile(POSITION, JsonPrimitive(index + 1.0), now) })
    }

    private fun changeEntry(entryId: String, change: (JsonObject) -> JsonObject) =
        withEntries(json.entries().map { if (it.text(ID) == entryId) change(it) else it })

    private fun withEntries(entries: List<JsonObject>) = ChecklistContent(json.with(ENTRIES, JsonArray(entries)))

    companion object {
        const val ENCODING = "json"

        const val TITLE = "title"
        private const val ENTRIES = "entries"
        private const val ID = "id"
        const val TEXT = "text"
        private const val CHECKED = "checked"
        private const val POSITION = "position"
        private const val VALUE = "value"
        private const val CHANGED_AT = "changed_at"

        fun empty(title: String) = ChecklistContent(JsonObject(mapOf(ENTRIES to JsonArray(emptyList())))).withTitle(title)

        /** `null` if this version of the App cannot read the content; it must not change such an Item. */
        fun parse(encoding: String, content: String): ChecklistContent? {
            val json = parseJson(content) as? JsonObject
            val entries = json?.get(ENTRIES) as? JsonArray
            val ids = entries?.map { ((it as? JsonObject)?.get(ID) as? JsonPrimitive)?.contentOrNull }
            val isReadable = encoding == ENCODING && ids != null && null !in ids && ids.toSet().size == ids.size
            return if (isReadable) ChecklistContent(json!!) else null
        }

        /** `null` if it is no JSON. */
        fun parseJson(text: String): JsonElement? = try {
            Json.parseToJsonElement(text)
        } catch (e: SerializationException) {
            null
        } catch (e: StackOverflowError) { // nested too deeply; the Core does not check the content
            null
        }

        private fun JsonObject.entries() = (getValue(ENTRIES) as JsonArray).map { it as JsonObject }

        private fun JsonObject.with(field: String, value: JsonElement) = JsonObject(this + (field to value))

        private fun JsonObject.text(field: String) = (get(field) as? JsonPrimitive)?.contentOrNull.orEmpty()

        private fun JsonObject.volatileField(field: String, part: String) = (get(field) as? JsonObject)?.get(part) as? JsonPrimitive

        private val JsonObject.position get() = volatileField(POSITION, VALUE)?.doubleOrNull ?: 0.0

        private val JsonObject.isChecked get() = volatileField(CHECKED, VALUE)?.booleanOrNull ?: false

        /** The User made this change after the previous one, even if the clock of this device is behind that of the other. */
        private fun JsonObject.timeOfChange(field: String, now: Long) =
            maxOf(now, (volatileField(field, CHANGED_AT)?.longOrNull ?: 0) + 1)

        private fun JsonObject.withVolatile(field: String, value: JsonPrimitive, now: Long): JsonObject {
            val previous = get(field) as? JsonObject ?: JsonObject(emptyMap())
            return with(field, previous.with(VALUE, value).with(CHANGED_AT, JsonPrimitive(timeOfChange(field, now))))
        }
    }
}
