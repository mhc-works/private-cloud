package mhc.privatecloud.logic

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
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
 * creates the Sessions. The tests share the User, so each looks only at its own Checklists.
 */
class TwoDevicesTest {
    private val databaseFiles = mutableListOf<File>()
    private val phone = Device("phone")
    private val tablet = Device("tablet")

    @AfterTest
    fun deleteDatabases() {
        phone.database.close()
        tablet.database.close()
        for (file in databaseFiles) for (suffix in listOf("", "-wal", "-shm", ".lck")) File(file.path + suffix).delete()
    }

    private enum class Failing { BEFORE_THE_CORE, AFTER_THE_CORE }

    /** The logic of the App on one device. */
    private inner class Device(private val token: String) {
        private val file = File.createTempFile("items", ".db").also(databaseFiles::add)
        var requestCount = 0
        var failingRequest: Pair<Int, Failing>? = null

        private val client = OkHttpClient.Builder().addInterceptor { chain ->
            val failing = failingRequest?.takeIf { it.first == requestCount }?.second
            requestCount++
            if (failing == Failing.BEFORE_THE_CORE) throw IOException("no network")
            val response = chain.proceed(chain.request())
            if (failing == Failing.AFTER_THE_CORE) {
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
                CoreConnection(checkNotNull(System.getenv("TEST_CORE_URL")) { "run scripts/two-devices-test.sh" }, it.text, client)
            }
        }

        /** The process ends and starts again: only the file is left. */
        fun restartApp() {
            database.close()
            database = fileDatabase(file)
            startApp()
        }

        suspend fun synchronize() = assertEquals(SyncResult.Done, sync.run())

        /** After a restore the Core knows no Session. The User signs in again, and the Items are still there. */
        suspend fun signInAgain() {
            assertEquals(SyncResult.NoSession, sync.run())
            assertEquals(null, sessions.token)
            runSql("INSERT INTO core.sessions (user_id, token_hash) SELECT id, sha256('$token') FROM core.users;")
            sessions.token = token
        }

        suspend fun checklist(id: String) = checklists.all.first().single { it.id == id }

        suspend fun find(id: String) = checklists.all.first().find { it.id == id }

        suspend fun entryId(id: String, text: String) = checklist(id).entries.single { it.text == text }.id

        suspend fun check(id: String, text: String) = checklists.setChecked(id, entryId(id, text), true)

        suspend inline fun <reified T : ChecklistConflict> conflict(id: String) = checklist(id).conflicts.single() as T

        suspend fun content(id: String) = database.items().item(id)?.content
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

    @Test
    fun `both devices change a Checklist offline and then show the same`() = runBlocking {
        val id = sharedChecklist("Passport", "Socks", "Book")

        phone.check(id, "Passport")
        phone.checklists.addEntry(id, "Camera")
        phone.checklists.move(id, phone.entryId(id, "Book"), steps = -2)
        tablet.checklists.rename(id, seen = "Trip", title = "Rome")
        tablet.checklists.deleteEntry(id, tablet.entryId(id, "Socks"))
        phone.synchronize()
        tablet.synchronize()

        assertSameState(id)
        assertEquals("Rome", phone.checklist(id).title)
        assertEquals(listOf("Book" to false, "Passport" to true, "Camera" to false), entries(phone, id))
        assertEquals(emptyList(), phone.checklist(id).conflicts)
    }

    @Test
    fun `the check mark that the User set last wins, not the one sent last`() = runBlocking {
        val id = sharedChecklist("Passport", "Socks")
        tablet.check(id, "Passport")
        Thread.sleep(5)
        phone.check(id, "Passport")
        phone.check(id, "Socks")
        phone.checklists.resetChecks(id)

        phone.synchronize()
        tablet.synchronize()

        assertSameState(id)
        assertEquals(listOf("Passport" to false, "Socks" to false), entries(phone, id))
    }

    @Test
    fun `two texts for the same entry become a Conflict on both devices`() = runBlocking {
        val id = checklistWithTwoTexts()
        assertSameState(id)
        for (device in listOf(phone, tablet)) {
            assertEquals(listOf("ID card" to false), entries(device, id))
            assertEquals("Visa", device.conflict<ChecklistConflict.Texts>(id).others.single().text)
        }
    }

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
    fun `a deleted Checklist disappears from the other device`() = runBlocking {
        val id = sharedChecklist("Passport")
        phone.checklists.delete(id, seen = emptyList())
        phone.synchronize()
        tablet.synchronize()
        assertEquals(null, tablet.find(id))
    }

    /** The network fails at every request of the Sync, before and after the Core handled it, and the App restarts. */
    @Test
    fun `an interruption at any point neither loses nor doubles anything`() = runBlocking {
        for (failing in Failing.entries) {
            var failingRequest = 0
            do {
                val id = sharedChecklist("Passport", "Socks")
                phone.check(id, "Passport")
                phone.checklists.addEntry(id, "Camera")
                val newId = checkNotNull(phone.checklists.create("New"))
                phone.requestCount = 0
                phone.failingRequest = failingRequest to failing
                val result = phone.sync.run()
                val wasInterrupted = phone.requestCount > failingRequest
                assertEquals(wasInterrupted, result != SyncResult.Done)
                phone.failingRequest = null
                phone.restartApp()

                // Meanwhile both devices go on.
                phone.checklists.addEntry(id, "Book")
                phone.checklists.addEntry(newId, "Tent")
                tablet.check(id, "Socks")
                tablet.synchronize()
                phone.synchronize()
                tablet.synchronize()

                val case = "$failing $failingRequest"
                assertSameState(id)
                val expected = listOf("Passport" to true, "Socks" to true, "Camera" to false, "Book" to false)
                assertEquals(expected, entries(tablet, id), case)
                assertEquals(listOf("Tent" to false), entries(tablet, newId), case)
                val states = tablet.checklists.all.first()
                assertEquals(states.size, phone.checklists.all.first().size, case)
                assertTrue(states.none { it.conflicts.isNotEmpty() && it.id in listOf(id, newId) }, case)
                failingRequest++
            } while (wasInterrupted)
            assertTrue(failingRequest > 2, "push and fetch were both interrupted")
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

        val session = fingerprint("phone")
        phone.items.reload(session, checkNotNull(phone.items.owner(session)?.dataState))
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
            saveCoreState()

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

            restoreCoreState()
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

    // --- The database of the Core ---

    private fun inDatabaseContainer(vararg command: String, input: String = "") {
        val container = checkNotNull(System.getenv("TEST_DATABASE_CONTAINER")) { "run scripts/two-devices-test.sh" }
        val process = ProcessBuilder("docker", "exec", "-i", container, *command).redirectErrorStream(true).start()
        process.outputStream.use { it.write(input.toByteArray()) }
        val output = process.inputStream.bufferedReader().readText()
        assertEquals(0, process.waitFor(), output)
    }

    private fun runSql(sql: String) =
        inDatabaseContainer("psql", "--quiet", "--username=postgres", "--set=ON_ERROR_STOP=1", "--single-transaction", input = sql)

    private fun saveCoreState() = inDatabaseContainer(
        "pg_dump",
        "--username=postgres",
        "--data-only",
        "--schema=core",
        "--disable-triggers",
        "--file=$SAVED_CORE_STATE",
    )

    /** What the command `restore` leaves behind (core/src/backup/restore.rs): the old rows, no Session, another state of the data. */
    private fun restoreCoreState() = runSql(
        """
        DO ${'$'}${'$'} BEGIN
          EXECUTE (SELECT 'TRUNCATE ' || string_agg(format('%I.%I', schemaname, tablename), ', ') FROM pg_tables WHERE schemaname = 'core');
        END ${'$'}${'$'};
        \i $SAVED_CORE_STATE
        DELETE FROM core.sessions;
        UPDATE core.data_state SET id = gen_random_uuid();
        """.trimIndent(),
    )

    private companion object {
        /** In the container of the database. */
        const val SAVED_CORE_STATE = "/tmp/saved-core-state.sql"
    }
}
