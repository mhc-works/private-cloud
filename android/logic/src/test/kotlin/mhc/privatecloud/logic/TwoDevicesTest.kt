package mhc.privatecloud.logic

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.OkHttpClient
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * Two devices of one User against the real Core with its database. scripts/two-devices-test.sh starts the Core and
 * creates the User. The tests share the User, so each looks only at its own Checklists. What the Web App can do too is
 * in vertrag/two-devices.json; here are the decisions on Conflicts and what is only about the database of the App.
 */
class TwoDevicesTest {
    private val databaseFiles = mutableListOf<File>()
    private val phone = Device()
    private val tablet = Device()

    @AfterTest
    fun deleteDatabases() {
        phone.database.close()
        tablet.database.close()
        for (file in databaseFiles) for (suffix in listOf("", "-wal", "-shm", ".lck")) File(file.path + suffix).delete()
    }

    /** The logic of the App on one device. */
    private inner class Device : ScenarioDevice {
        private val token = UUID.randomUUID().toString().also { coreState("sign-in", it) }
        val session = fingerprint(token)
        private val file = File.createTempFile("items", ".db").also(databaseFiles::add)
        private var requestCount = 0
        private var failingRequest: Pair<Int, String>? = null

        private val client = OkHttpClient.Builder().addInterceptor { chain ->
            val failing = failingRequest?.takeIf { it.first == requestCount }?.second
            requestCount++
            if (failing == BEFORE_THE_CORE) throw IOException("no network")
            val response = chain.proceed(chain.request())
            if (failing == AFTER_THE_CORE) {
                response.close()
                throw IOException("the answer is lost")
            }
            response
        }.build()
        private val sessions = MemorySessionStore(token)

        var database = fileDatabase(file)
            private set
        lateinit var items: LocalItems
            private set
        lateinit var checklists: Checklists
            private set
        lateinit var sync: Sync
            private set

        init {
            startApp()
        }

        private fun startApp() {
            items = LocalItems(database)
            checklists = Checklists(items, onChange = {})
            sync = Sync(items, MemoryAddressStore(address("core.example.org")), sessions) {
                CoreConnection(environment("TEST_CORE_URL"), it.text, client)
            }
        }

        /** The process ends and starts again: only the file is left. */
        private fun restartApp() {
            database.close()
            database = fileDatabase(file)
            startApp()
        }

        suspend fun synchronize() = assertEquals(SyncResult.Done, sync.run())

        /** After a restore the Core knows no Session. The User signs in again, and the Items are still there. */
        suspend fun signInAgain() {
            assertEquals(SyncResult.NoSession, sync.run())
            assertEquals(null, sessions.token)
            coreState("sign-in", token)
            sessions.token = token
        }

        suspend fun checklist(id: String) = checklists.all.first().single { it.id == id }

        suspend fun find(id: String) = checklists.all.first().find { it.id == id }

        suspend fun entryId(id: String, text: String) = checklist(id).entries.single { it.text == text }.id

        suspend fun check(id: String, text: String) = checklists.setChecked(id, entryId(id, text), true)

        suspend inline fun <reified T : ChecklistConflict> conflict(id: String) = checklist(id).conflicts.single() as T

        suspend fun content(id: String) = database.items().item(id)?.content

        override suspend fun perform(step: JsonObject): JsonElement {
            val id = step["checklist"]?.jsonPrimitive?.content.orEmpty()
            val text = step["text"]?.jsonPrimitive?.content.orEmpty()
            suspend fun entryId() = entryId(id, step.text("entry"))
            when (val action = step.text("action")) {
                "create" -> return JsonPrimitive(checklists.create(text))
                "add" -> assertEquals(TextResult.SAVED, checklists.addEntry(id, text))
                "check" -> checklists.setChecked(id, entryId(), true)
                "reset" -> checklists.resetChecks(id)
                "move" -> checklists.move(id, entryId(), step.getValue("steps").jsonPrimitive.int)
                "rename" -> assertEquals(TextResult.SAVED, checklists.rename(id, seen = checklist(id).title, title = text))
                "change" -> assertEquals(TextResult.SAVED, checklists.changeText(id, entryId(), seen = step.text("entry"), text = text))
                "delete_entry" -> checklists.deleteEntry(id, entryId())
                "delete" -> checklists.delete(id, seen = checklist(id).conflicts)
                "sync" -> synchronize()
                "interrupted_sync" -> return JsonPrimitive(interruptedSync(step.getValue("request").jsonPrimitive.int, step.text("phase")))
                "sign_in_again" -> signInAgain()
                "state" -> return state(id)
                "content" -> return JsonPrimitive(content(id))
                "counts" -> return JsonObject(
                    mapOf(
                        "waiting" to JsonPrimitive(items.waitingCount.first()),
                        "checklists" to JsonPrimitive(checklists.all.first().size),
                    ),
                )
                else -> error("unknown action $action")
            }
            return JsonNull
        }

        /** The App restarts after it. Returns whether there was such a request. */
        private suspend fun interruptedSync(request: Int, phase: String): Boolean {
            requestCount = 0
            failingRequest = request to phase
            val result = sync.run()
            failingRequest = null
            val wasInterrupted = requestCount > request
            assertEquals(wasInterrupted, result != SyncResult.Done)
            restartApp()
            return wasInterrupted
        }

        /** In the form of `expected`. */
        private suspend fun state(id: String): JsonElement {
            val checklist = find(id) ?: return JsonNull
            val conflicts = checklist.conflicts.map { conflict ->
                val versions = when (conflict) {
                    is ChecklistConflict.Texts -> conflict.others.map { JsonPrimitive(it.text) }
                    is ChecklistConflict.Deletion -> conflict.versionIds.map { JsonNull }
                    is ChecklistConflict.Contents -> conflict.others.map { JsonObject(shown(it.title, it.entries)) }
                    is ChecklistConflict.Unreadable -> error("$conflict")
                }
                val entry = checklist.entries.find { it.id == conflict.entryId }?.text
                JsonObject(mapOf("entry" to JsonPrimitive(entry), "versions" to JsonArray(versions)))
            }
            return JsonObject(shown(checklist.title, checklist.entries) + ("conflicts" to JsonArray(conflicts)))
        }

        private fun shown(title: String, entries: List<ChecklistEntry>) = mapOf(
            "title" to JsonPrimitive(title),
            "entries" to JsonArray(entries.map { JsonPrimitive("[${if (it.isChecked) "x" else " "}] ${it.text}") }),
        )
    }

    /** A Checklist that both devices have. */
    private suspend fun sharedChecklist(vararg texts: String): String {
        phone.synchronize()
        val id = checkNotNull(phone.checklists.create("Trip"))
        for (text in texts) phone.checklists.addEntry(id, text)
        phone.synchronize()
        tablet.synchronize()
        return id
    }

    private suspend fun assertSameState(id: String) {
        // The first device learns only now what the Core merged after the second one sent its changes.
        phone.synchronize()
        assertEquals(phone.content(id), tablet.content(id))
        assertEquals(0, phone.items.waitingCount.first())
        assertEquals(0, tablet.items.waitingCount.first())
    }

    private suspend fun entries(device: Device, id: String) = device.checklist(id).entries.map { it.text to it.isChecked }

    /** Both devices write another text for the only entry, and both know of the Conflict. The phone was first. */
    private suspend fun checklistWithTwoTexts(): String {
        val id = sharedChecklist("Passport")
        for ((device, text) in listOf(phone to "ID card", tablet to "Visa")) {
            device.checklists.changeText(id, device.entryId(id, "Passport"), seen = "Passport", text = text)
            device.synchronize()
        }
        phone.synchronize()
        return id
    }

    private suspend fun texts(device: Device, id: String) = device.checklist(id).entries.map { it.text }

    @Test
    fun `a decision made offline reaches the other device`() = runBlocking {
        val id = checklistWithTwoTexts()
        val conflict = phone.conflict<ChecklistConflict.Texts>(id)
        phone.checklists.chooseText(id, conflict, "Visa")
        phone.checklists.addEntry(id, "Camera")
        tablet.checklists.addEntry(id, "Book")
        assertEquals(listOf("Visa", "Camera"), texts(phone, id))

        phone.synchronize()
        tablet.synchronize()
        assertSameState(id)
        assertEquals(setOf("Visa", "Camera", "Book"), texts(tablet, id).toSet())
        for (device in listOf(phone, tablet)) assertEquals(emptyList(), device.checklist(id).conflicts)
    }

    @Test
    fun `keeping both texts on both devices gives two entries, not three`() = runBlocking {
        val id = checklistWithTwoTexts()
        for (device in listOf(phone, tablet)) device.checklists.keepAllTexts(id, device.conflict(id))
        phone.synchronize()
        tablet.synchronize()
        assertSameState(id)
        assertEquals(listOf("ID card", "Visa"), texts(phone, id))
        assertEquals(emptyList(), phone.checklist(id).conflicts)
    }

    @Test
    fun `two devices that decide differently lose no text`() = runBlocking {
        for ((phoneChoice, tabletChoice) in listOf("ID card" to "Visa", "Visa" to "ID card", null to "Visa", "Visa" to null)) {
            val id = checklistWithTwoTexts()
            for ((device, choice) in listOf(phone to phoneChoice, tablet to tabletChoice)) {
                val conflict = device.conflict<ChecklistConflict.Texts>(id)
                if (choice == null) device.checklists.keepAllTexts(id, conflict) else device.checklists.chooseText(id, conflict, choice)
            }
            phone.synchronize()
            tablet.synchronize()
            assertSameState(id)
            val others = phone.checklist(id).conflicts.flatMap { (it as ChecklistConflict.Texts).others }.map { it.text }
            assertEquals(setOf("ID card", "Visa"), (texts(phone, id) + others).toSet(), "$phoneChoice, $tabletChoice")
        }
    }

    private suspend fun checklistWithTwoTitles(): String {
        val id = sharedChecklist()
        for ((device, title) in listOf(phone to "Rome", tablet to "Paris")) {
            device.checklists.rename(id, seen = "Trip", title = title)
            device.synchronize()
        }
        phone.synchronize()
        return id
    }

    @Test
    fun `two devices that choose different titles are asked again`() = runBlocking {
        val id = checklistWithTwoTitles()
        for ((device, title) in listOf(phone to "Paris", tablet to "Rome")) {
            device.checklists.chooseText(id, device.conflict(id), title)
            device.synchronize()
        }
        assertSameState(id)
        val conflict = phone.conflict<ChecklistConflict.Texts>(id)
        assertEquals(setOf("Rome", "Paris"), setOf(conflict.shown, conflict.others.single().text))
    }

    @Test
    fun `if one device deletes an entry and the other keeps it, the text stays`() = runBlocking {
        for ((deleting, keeping) in listOf(phone to tablet, tablet to phone)) {
            val id = sharedChecklist("Passport")
            val entryId = phone.entryId(id, "Passport")
            phone.checklists.deleteEntry(id, entryId)
            tablet.checklists.changeText(id, entryId, seen = "Passport", text = "Visa")
            phone.synchronize()
            tablet.synchronize()
            phone.synchronize()
            deleting.checklists.deleteEntry(id, entryId, deleting.conflict(id))
            keeping.checklists.keep(id, keeping.conflict(id))
            phone.synchronize()
            tablet.synchronize()
            assertSameState(id)
            assertEquals(listOf("Visa"), texts(phone, id))
            phone.conflict<ChecklistConflict.Deletion>(id)
        }
    }

    @Test
    fun `two titles become the chosen one`() = runBlocking {
        val id = checklistWithTwoTitles()
        tablet.checklists.chooseText(id, tablet.conflict(id), "Paris")
        tablet.synchronize()
        assertSameState(id)
        assertEquals("Paris", phone.checklist(id).title)
        assertEquals(emptyList(), phone.checklist(id).conflicts)
    }

    @Test
    fun `the User decides whether a deleted and changed entry stays`() = runBlocking {
        for (stays in listOf(true, false)) {
            val id = sharedChecklist("Passport", "Book")
            val entryId = phone.entryId(id, "Passport")
            phone.checklists.deleteEntry(id, entryId)
            tablet.checklists.changeText(id, entryId, seen = "Passport", text = "Visa")
            phone.synchronize()
            tablet.synchronize()
            assertSameState(id)
            assertEquals(listOf("Visa", "Book"), texts(phone, id))

            val conflict = phone.conflict<ChecklistConflict.Deletion>(id)
            assertEquals(entryId, conflict.entryId)
            if (stays) phone.checklists.keep(id, conflict) else phone.checklists.deleteEntry(id, entryId, conflict)
            phone.synchronize()
            tablet.synchronize()
            assertSameState(id)
            assertEquals(if (stays) listOf("Visa", "Book") else listOf("Book"), texts(tablet, id))
            assertEquals(emptyList(), tablet.checklist(id).conflicts)
        }
    }

    @Test
    fun `the User decides whether a deleted and changed Checklist stays`() = runBlocking {
        for (stays in listOf(true, false)) {
            val id = checklistWithTwoTexts() // these texts are open too
            phone.checklists.delete(id, seen = emptyList())
            tablet.checklists.addEntry(id, "Book")
            tablet.synchronize()
            phone.synchronize()
            tablet.synchronize()
            assertSameState(id)
            val conflicts = tablet.checklist(id).conflicts
            assertEquals(2, conflicts.size)

            if (stays) {
                tablet.checklists.keep(id, conflicts.filterIsInstance<ChecklistConflict.Deletion>().single())
            } else {
                tablet.checklists.delete(id, seen = conflicts)
            }
            tablet.synchronize()
            phone.synchronize()
            if (stays) {
                assertSameState(id)
                phone.conflict<ChecklistConflict.Texts>(id)
            } else {
                assertEquals(null, phone.find(id))
                assertEquals(null, tablet.find(id))
            }
        }
    }

    @Test
    fun `a reload changes nothing in a Core that has everything`() = runBlocking {
        val id = sharedChecklist("Passport", "Socks")
        // The Core makes a Revision of its own when it merges.
        phone.check(id, "Passport")
        tablet.check(id, "Socks")
        phone.synchronize()
        tablet.synchronize()
        assertSameState(id)
        val before = phone.checklists.all.first()

        phone.items.reload(phone.session, checkNotNull(phone.items.owner(phone.session)?.dataState))
        assertTrue(phone.items.waitingCount.first() > 0)
        phone.synchronize()

        assertEquals(before, phone.checklists.all.first())
        tablet.synchronize()
        assertSameState(id)
    }

    @Test
    fun `a restored Core gets back what it lacks`() = runBlocking {
        val id = sharedChecklist("Passport")
        // As if the Core had been restored from a Backup without this Item.
        val lostId = UUID.randomUUID().toString()
        val dao = phone.database.items()
        dao.putItem(checkNotNull(dao.item(id)).copy(id = lostId, revisionId = UUID.randomUUID().toString()))
        dao.putOwner(checkNotNull(dao.owner()).copy(dataState = UUID.randomUUID().toString()))

        phone.synchronize()
        tablet.synchronize()

        assertSameState(lostId)
        assertEquals(listOf("Passport" to false), entries(tablet, lostId))
    }

    /**
     * The Core goes back to an earlier state of its database. Both devices know newer changes, and one of them changes the
     * restored Core before the other one comes back. Then the change numbers alone no longer show the restore.
     */
    @Test
    fun `after a restore nothing is lost, although the Core already has new changes`() = runBlocking {
        for ((first, second) in listOf(phone to tablet, tablet to phone)) {
            val id = sharedChecklist("Passport", "Socks")
            val deletedId = sharedChecklist("Old")
            coreState("save")

            // The Core merges these changes, and then it loses them.
            first.check(id, "Passport")
            first.checklists.addEntry(id, "Camera")
            second.checklists.addEntry(id, "Map")
            second.checklists.deleteEntry(id, second.entryId(id, "Socks"))
            val lostId = checkNotNull(second.checklists.create("Lost"))
            second.checklists.addEntry(lostId, "Tent")
            second.checklists.delete(deletedId, seen = emptyList())
            for (device in listOf(first, second, first)) device.synchronize()
            // Only the second device knows this one.
            second.checklists.addEntry(id, "Charger")
            second.synchronize()
            val lastChange = checkNotNull(second.database.items().owner()).lastChange

            coreState("restore")
            second.checklists.addEntry(id, "Book") // waits for the Sync
            first.signInAgain()
            val newId = checkNotNull(first.checklists.create("New"))
            first.synchronize()
            do {
                first.checklists.addEntry(newId, "Entry")
                first.synchronize()
            } while (checkNotNull(first.database.items().owner()).lastChange <= lastChange)
            second.signInAgain()
            second.synchronize()
            first.synchronize()

            for (checklistId in listOf(id, lostId, newId)) assertSameState(checklistId)
            assertEquals(listOf("Tent" to false), entries(phone, lostId))
            // The Core has lost the common ancestor of these versions, so it keeps each one, and the User decides.
            val conflict = tablet.conflict<ChecklistConflict.Contents>(id)
            val versions = conflict.others.associateBy { version -> version.entries.associate { it.text to it.isChecked } }
            val ofFirst = mapOf("Passport" to true, "Camera" to false, "Map" to false)
            val ofSecond = ofFirst + mapOf("Charger" to false, "Book" to false)
            assertEquals(setOf(ofFirst, ofSecond), versions.keys)
            phone.conflict<ChecklistConflict.Deletion>(deletedId)

            tablet.checklists.chooseContent(id, conflict, versions.getValue(ofSecond).id)
            tablet.synchronize()
            assertSameState(id)
            assertEquals(ofSecond, entries(phone, id).toMap())
            assertEquals(emptyList(), phone.checklist(id).conflicts)
        }
    }

    // --- The scenarios of the contract (vertrag/two-devices.json) ---

    @Test
    fun `two Android Apps show what the contract expects`() = runBlocking { runScenarios(phone, tablet) }

    @Test
    fun `a Web App and an Android App show what the contract expects`() = runBlocking { WebApp().use { runScenarios(it, tablet) } }

    @Test
    fun `an Android App and a Web App show what the contract expects`() = runBlocking { WebApp().use { runScenarios(phone, it) } }

    private suspend fun runScenarios(phone: ScenarioDevice, tablet: ScenarioDevice) {
        val scenarios = Json.parseToJsonElement(File(environment("TEST_SCENARIOS")).readText()).jsonObject.getValue("scenarios").jsonArray
        assertTrue(scenarios.isNotEmpty())
        for (scenario in scenarios.map { it.jsonObject }) {
            val hasInterruption = scenario.getValue("steps").jsonArray.any { it.jsonObject.text("action") == "interrupted_sync" }
            for (phase in if (hasInterruption) listOf(BEFORE_THE_CORE, AFTER_THE_CORE) else listOf(BEFORE_THE_CORE)) {
                var request = 0
                while (runScenario(scenario, phone, tablet, request, phase)) request++
                if (hasInterruption) assertTrue(request > 1, "push and fetch were both interrupted")
            }
        }
    }

    /** Returns whether the request number [failingRequest] was interrupted. */
    private suspend fun runScenario(
        scenario: JsonObject,
        phone: ScenarioDevice,
        tablet: ScenarioDevice,
        failingRequest: Int,
        phase: String,
    ): Boolean {
        val case = "${scenario.text("name")} ($phase $failingRequest)"
        val ids = mutableMapOf<String, String>()
        var wasInterrupted = false

        suspend fun perform(step: JsonObject) {
            delay(2) // a later step has a later time
            val action = step.text("action")
            if (action == "save_core") return coreState("save")
            if (action == "restore_core") return coreState("restore")
            val device = if (step.text("device") == "phone") phone else tablet
            val name = step["checklist"]?.jsonPrimitive?.content
            if (action == "create") {
                ids[name!!] = device.perform(step("create", "text" to name)).jsonPrimitive.content
                return
            }
            val withId = name?.let { JsonObject(step + ("checklist" to JsonPrimitive(ids.getValue(it)))) } ?: step
            val interruption = mapOf("request" to JsonPrimitive(failingRequest), "phase" to JsonPrimitive(phase))
            val answer = device.perform(if (action == "interrupted_sync") JsonObject(withId + interruption) else withId)
            if (action == "interrupted_sync") wasInterrupted = answer.jsonPrimitive.boolean
        }

        phone.perform(step("sync"))
        perform(step("create", "device" to "phone", "checklist" to "Trip"))
        for (text in scenario.getValue("entries").jsonArray) {
            perform(step("add", "device" to "phone", "checklist" to "Trip", "text" to text.jsonPrimitive.content))
        }
        for (device in listOf(phone, tablet)) device.perform(step("sync"))
        for (step in scenario.getValue("steps").jsonArray) perform(step.jsonObject)
        // The phone learns only at the end what the Core merged after the tablet sent its changes.
        for (device in listOf(phone, tablet, phone)) device.perform(step("sync"))

        for ((name, expected) in scenario.getValue("expected").jsonObject) {
            val id = ids.getValue(name)
            for (device in listOf(
                phone,
                tablet,
            )) {
                assertEquals(sorted(expected), sorted(device.perform(step("state", "checklist" to id))), case)
            }
            if (expected == JsonNull) continue
            val contents = listOf(phone, tablet).map { it.perform(step("content", "checklist" to id)) }
            assertEquals(contents[0], contents[1], case)
        }
        val counts = listOf(phone, tablet).map { it.perform(step("counts")).jsonObject }
        assertEquals(counts[0], counts[1], "$case: nothing is there twice")
        assertEquals(JsonPrimitive(0), counts[0]["waiting"], case)
        return wasInterrupted
    }

    /** The order in which the Core received the versions of a Conflict says nothing. */
    private fun sorted(state: JsonElement): JsonElement {
        if (state !is JsonObject) return state
        val conflicts = state.getValue("conflicts").jsonArray.map { conflict ->
            val versions = conflict.jsonObject.getValue("versions").jsonArray.sortedBy { it.toString() }
            JsonObject(conflict.jsonObject + ("versions" to JsonArray(versions)))
        }
        return JsonObject(state + ("conflicts" to JsonArray(conflicts)))
    }

    /** The logic of the Web App in a process of its own (web/two-devices-test/remote-device.ts). */
    private class WebApp :
        ScenarioDevice,
        AutoCloseable {
        private val process = ProcessBuilder(
            environment("TEST_WEB_DEVICE").split(" "),
        ).redirectError(ProcessBuilder.Redirect.INHERIT).start()
        private val steps = process.outputStream.bufferedWriter()
        private val answers = process.inputStream.bufferedReader()

        override suspend fun perform(step: JsonObject): JsonElement {
            steps.write("$step\n")
            steps.flush()
            val answer = Json.parseToJsonElement(checkNotNull(answers.readLine()) { "the Web App stopped" }).jsonObject
            return checkNotNull(answer["value"]) { "Web App: ${answer["error"]}" }
        }

        override fun close() = process.destroy()
    }

    private companion object {
        const val BEFORE_THE_CORE = "before_the_core"
        const val AFTER_THE_CORE = "after_the_core"

        fun environment(name: String) = checkNotNull(System.getenv(name)) { "run scripts/two-devices-test.sh" }

        fun coreState(vararg command: String) {
            val process = ProcessBuilder(environment("TEST_CORE_STATE_SCRIPT"), *command).redirectErrorStream(true).start()
            val output = process.inputStream.bufferedReader().readText()
            assertEquals(0, process.waitFor(), output)
        }

        fun step(action: String, vararg fields: Pair<String, String>) =
            JsonObject((fields.toList() + ("action" to action)).associate { (name, value) -> name to JsonPrimitive(value) })

        fun JsonObject.text(field: String) = getValue(field).jsonPrimitive.content
    }
}

/** A device that does the steps of vertrag/two-devices.json and answers the questions of the test. */
private interface ScenarioDevice {
    suspend fun perform(step: JsonObject): JsonElement
}
