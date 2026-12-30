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
    private inner class Device(token: String) {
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

        suspend fun checklist(id: String) = checklists.all.first().single { it.id == id }

        suspend fun find(id: String) = checklists.all.first().find { it.id == id }

        suspend fun entryId(id: String, text: String) = checklist(id).entries.single { it.text == text }.id

        suspend fun check(id: String, text: String) = checklists.setChecked(id, entryId(id, text), true)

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
        assertEquals(false, phone.checklist(id).hasConflict)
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
        val id = sharedChecklist("Passport")
        for ((device, text) in listOf(phone to "ID card", tablet to "Visa")) {
            device.checklists.changeText(id, device.entryId(id, "Passport"), seen = "Passport", text = text)
            device.synchronize()
        }

        assertSameState(id)
        for (device in listOf(phone, tablet)) {
            assertEquals(listOf("ID card" to false), entries(device, id))
            assertTrue(device.checklist(id).hasConflict)
            assertTrue(checkNotNull(device.database.items().item(id)).hasConflict)
        }
    }

    @Test
    fun `a deleted Checklist disappears from the other device`() = runBlocking {
        val id = sharedChecklist("Passport")
        phone.checklists.delete(id)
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
                assertTrue(states.none { it.hasConflict && it.id in listOf(id, newId) }, case)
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
}
