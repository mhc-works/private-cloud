package mhc.privatecloud.logic

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Everything here happens without a network. */
class ChecklistsTest {
    private var time = 1_000L
    private val database = memoryDatabase()
    private val items = LocalItems(database, now = { time })
    private var changeCount = 0
    private val checklists = Checklists(items, onChange = { changeCount++ })

    @BeforeTest
    fun signIn() = runBlocking<Unit> { items.claim(LocalOwner("core.example.org", "u-1", fingerprint("token"))) }

    private suspend fun create(vararg texts: String): String {
        val id = checkNotNull(checklists.create("Trip"))
        for (text in texts) checklists.addEntry(id, text)
        return id
    }

    private suspend fun checklist(id: String) = checklists.all.first().single { it.id == id }

    private suspend fun texts(id: String) = checklist(id).entries.map { it.text }

    private suspend fun entryId(id: String, text: String) = checklist(id).entries.single { it.text == text }.id

    /** A Checklist that came from another device or another version of the App. */
    private suspend fun received(content: String, encoding: String = "json"): String {
        database.items().putItem(LocalItem("i-1", "checklists", "checklist", "r-1", encoding, content, deleted = false, editedAt = 0))
        return "i-1"
    }

    private suspend fun content(id: String) = checkNotNull(database.items().item(id)).content

    @Test
    fun `create, check, rename and delete`() = runBlocking {
        val id = create("Passport", " Socks ")
        checklists.setChecked(id, entryId(id, "Socks"), true)
        assertEquals(TextResult.SAVED, checklists.rename(id, seen = "Trip", title = "Trip to Rome"))
        assertEquals(TextResult.SAVED, checklists.changeText(id, entryId(id, "Passport"), seen = "Passport", text = "ID card"))

        val checklist = checklist(id)
        assertEquals("Trip to Rome", checklist.title)
        assertEquals(listOf("ID card" to false, "Socks" to true), checklist.entries.map { it.text to it.isChecked })
        assertTrue(checklist.isWaiting)

        checklists.deleteEntry(id, entryId(id, "Socks"))
        assertEquals(listOf("ID card"), texts(id))
        checklists.delete(id, seen = emptyList())
        assertEquals(emptyList(), checklists.all.first())
        assertEquals(1, items.waitingCount.first(), "the Core learns of the deletion")
    }

    // The user interface shows checked entries below the open ones, but only there.
    @Test
    fun `checking an entry keeps its place`() = runBlocking {
        val id = create("a", "b", "c")
        for (isChecked in listOf(true, false)) {
            checklists.setChecked(id, entryId(id, "a"), isChecked)
            assertEquals(listOf("a" to isChecked, "b" to false, "c" to false), checklist(id).entries.map { it.text to it.isChecked })
        }
    }

    @Test
    fun `the Checklist edited last comes first`() = runBlocking {
        val first = create()
        time++
        val second = create()
        assertEquals(listOf(second, first), checklists.all.first().map { it.id })
        time++
        checklists.addEntry(first, "Passport")
        assertEquals(listOf(first, second), checklists.all.first().map { it.id })
    }

    @Test
    fun `moving changes only the moved entry`() = runBlocking {
        val id = create("a", "b", "c")
        val before = content(id)
        checklists.move(id, entryId(id, "c"), steps = -1)
        assertEquals(listOf("a", "c", "b"), texts(id))
        for (text in listOf("a", "b")) assertTrue(entryJson(before, text) in content(id), "$text stays as it was")

        checklists.move(id, entryId(id, "a"), steps = 1)
        assertEquals(listOf("c", "a", "b"), texts(id))
        checklists.move(id, entryId(id, "b"), steps = 1)
        checklists.move(id, entryId(id, "c"), steps = -1)
        assertEquals(listOf("c", "a", "b"), texts(id), "the ends stay the ends")
    }

    private fun entryJson(content: String, text: String) = Regex("""\{"id":"[^"]+","text":"$text".*?\}.*?\}""").find(content)!!.value

    // Halving the distance has an end, and two devices can give two entries the same position.
    @Test
    fun `moving works without a number between two entries`() = runBlocking {
        val id = received(
            """{"title":"T","entries":[
               {"id":"a","text":"a","position":{"value":1,"changed_at":1}},{"id":"b","text":"b","position":{"value":1,"changed_at":1}},
               {"id":"c","text":"c","position":{"value":1,"changed_at":1}}]}""",
        )
        checklists.move(id, "c", steps = -1)
        assertEquals(listOf("a", "c", "b"), texts(id))

        repeat(200) {
            val last = texts(id).last()
            val expected = texts(id).toMutableList().apply { add(1, removeLast()) }
            checklists.move(id, last, steps = -1)
            assertEquals(expected, texts(id))
        }
    }

    @Test
    fun `resetting changes every check mark at the same time`() = runBlocking {
        val id = create("a", "b")
        time = 5_000
        checklists.setChecked(id, entryId(id, "a"), true)
        time = 9_000
        checklists.resetChecks(id)

        assertEquals(listOf(false, false), checklist(id).entries.map { it.isChecked })
        assertEquals(2, Regex(""""checked":\{"value":false,"changed_at":9000\}""").findAll(content(id)).count(), content(id))
    }

    // The clock of this device can be behind that of the other one.
    @Test
    fun `a change is later than the one that the User saw`() = runBlocking {
        val id = received("""{"title":"T","entries":[{"id":"a","text":"a","checked":{"value":true,"changed_at":7000}}]}""")
        checklists.setChecked(id, "a", false)
        assertTrue(""""checked":{"value":false,"changed_at":7001}""" in content(id), content(id))
    }

    @Test
    fun `a change keeps the fields of a newer version`() = runBlocking {
        val id = received(
            """{"title":"T","color":{"x":1.50},"entries":[{"id":"a","text":"a","due":9007199254740993,"checked":{"value":true,"changed_at":1,"by":"x"}}]}""",
        )
        checklists.setChecked(id, "a", false)
        checklists.rename(id, seen = "T", title = "U")
        assertEquals(
            """{"title":"U","color":{"x":1.50},"entries":[{"id":"a","text":"a","due":9007199254740993,"checked":{"value":false,"changed_at":1000,"by":"x"}}]}""",
            content(id),
        )
    }

    @Test
    fun `an unreadable Checklist never changes, but the User can delete it`() = runBlocking {
        for ((content, encoding) in listOf(
            "AAEC" to "sealed/9",
            """{"title":"T","entries":[]}""" to "json/2",
            "{" to "json",
            "[".repeat(200_000) to "json",
            """{"title":"T"}""" to "json",
            """{"title":"T","entries":[{"id":"a"},{"id":"a"}]}""" to "json",
        )) {
            val id = received(content, encoding)
            assertFalse(checklist(id).isReadable, content)
            checklists.addEntry(id, "a")
            checklists.rename(id, seen = "", title = "U")
            assertEquals(content, content(id))
            checklists.delete(id, seen = emptyList())
            assertEquals(emptyList(), checklists.all.first())
        }
    }

    @Test
    fun `a text that the Sync changed meanwhile is not overwritten`() = runBlocking {
        val id = create("Passport")
        val entryId = entryId(id, "Passport")
        checklists.changeText(id, entryId, seen = "Passport", text = "from the Sync")

        assertEquals(TextResult.CHANGED_MEANWHILE, checklists.changeText(id, entryId, seen = "Passport", text = "typed"))
        assertEquals(TextResult.CHANGED_MEANWHILE, checklists.rename(id, seen = "Old", title = "typed"))
        assertEquals(listOf("from the Sync"), texts(id))

        checklists.deleteEntry(id, entryId)
        assertEquals(TextResult.SAVED, checklists.changeText(id, entryId, seen = "from the Sync", text = "typed"))
        assertEquals(listOf("typed"), texts(id), "the text survives the deleted entry")
    }

    @Test
    fun `a Checklist cannot grow over the limit of the Core`() = runBlocking {
        val id = create("a")
        val before = content(id)
        assertEquals(TextResult.TOO_LARGE, checklists.addEntry(id, "x".repeat(256 * 1024)))
        assertEquals(before, content(id))
        assertNull(checklists.create("x".repeat(256 * 1024)))
    }

    @Test
    fun `only a change asks for a Sync`() = runBlocking {
        val id = create("a")
        val before = changeCount
        checklists.changeText(id, entryId(id, "a"), seen = "other", text = "b")
        assertEquals(before, changeCount)
        checklists.setChecked(id, entryId(id, "a"), true)
        assertEquals(before + 1, changeCount)
    }

    // --- Conflicts ---

    private suspend fun addVersion(id: String, versionId: String, entryId: String?, field: String?, content: String?) =
        database.items().addConflictVersions(
            listOf(
                LocalConflictVersion(id = versionId, itemId = id, entryId = entryId, field = field, encoding = "json", content = content),
            ),
        )

    private suspend fun conflicts(id: String) = checklist(id).conflicts

    private suspend fun resolvedIds(id: String) = database.items().queueOf(id).last().resolves

    private suspend fun receivedTrip() = received(
        """{"title":"Trip","entries":[{"id":"a","text":"Socks"},{"id":"b","text":"Book"}]}""",
    )

    @Test
    fun `the User chooses a text, and the rest stays open`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = "text", content = "\"Boots\"")
        addVersion(id, "v-2", entryId = null, field = "title", content = "\"Rome\"")
        val title = ChecklistConflict.Texts(null, "Trip", listOf(ChecklistConflict.Text("v-2", "Rome")))
        val text = ChecklistConflict.Texts("a", "Socks", listOf(ChecklistConflict.Text("v-1", "Boots")))
        assertEquals(listOf<ChecklistConflict>(title, text), conflicts(id))

        checklists.setChecked(id, "a", true)
        assertEquals(2, conflicts(id).size, "a check mark decides nothing")
        assertEquals(TextResult.SAVED, checklists.chooseText(id, title, "Rome"))
        assertEquals("Rome", checklist(id).title)
        assertEquals(listOf<ChecklistConflict>(text), conflicts(id))

        assertEquals(TextResult.SAVED, checklists.chooseText(id, text, "Socks"))
        assertEquals(listOf("Socks", "Book"), texts(id))
        assertEquals(emptyList(), conflicts(id))
        assertEquals("v-2 v-1", resolvedIds(id), "one Revision carries both decisions")
    }

    @Test
    fun `keeping the shown text also reaches the Core`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = "text", content = "\"Boots\"")
        checklists.chooseText(id, conflicts(id).single() as ChecklistConflict.Texts, "Socks")
        assertEquals("v-1", resolvedIds(id))
        assertEquals(1, items.waitingCount.first())
    }

    @Test
    fun `all texts of an entry stay as entries below each other`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = "text", content = "\"Boots\"")
        addVersion(id, "v-2", entryId = "a", field = "text", content = "\"Hat\"")
        assertEquals(TextResult.SAVED, checklists.keepAllTexts(id, conflicts(id).single() as ChecklistConflict.Texts))
        assertEquals(listOf("Socks", "Boots", "Hat", "Book"), texts(id))
        assertEquals("v-1 v-2", resolvedIds(id))
    }

    @Test
    fun `an entry that another device deleted stays or goes`() = runBlocking {
        val id = receivedTrip()
        for (entryId in listOf("a", "b")) addVersion(id, "v-$entryId", entryId = entryId, field = null, content = null)
        val (first, second) = conflicts(id).map { it as ChecklistConflict.Deletion }
        checklists.keep(id, first)
        checklists.deleteEntry(id, "b", second)
        assertEquals(listOf("Socks"), texts(id))
        assertEquals(emptyList(), conflicts(id))
        assertEquals("v-a v-b", resolvedIds(id))
    }

    @Test
    fun `the texts of an entry come before its deletion`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = null, content = null)
        addVersion(id, "v-2", entryId = "a", field = "text", content = "\"Boots\"")
        assertEquals(listOf(setOf("v-2"), setOf("v-1")), conflicts(id).map { it.versionIds })
    }

    @Test
    fun `deleting a Checklist decides every Conflict that the User saw`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = null, field = null, content = null)
        addVersion(id, "v-2", entryId = "a", field = "text", content = "\"Boots\"")
        val seen = conflicts(id)
        addVersion(id, "v-3", entryId = "b", field = "text", content = "\"Map\"")
        checklists.delete(id, seen)
        assertEquals("v-1 v-2", resolvedIds(id))
    }

    @Test
    fun `the User chooses the content of a Checklist that the Core could not merge`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = null, field = null, content = """{"title":"Rome","entries":[{"id":"c","text":"Map"}],"color":1}""")
        val conflict = conflicts(id).single() as ChecklistConflict.Contents
        assertEquals(listOf("Rome"), conflict.others.map { it.title })
        checklists.chooseContent(id, conflict, "v-1")
        assertEquals("Rome" to listOf("Map"), checklist(id).title to texts(id))
        assertTrue(""""color":1""" in content(id))
        assertEquals("v-1", resolvedIds(id))
    }

    @Test
    fun `a text that another device changed is not deleted unseen`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = null, content = null)
        val seen = conflicts(id).single() as ChecklistConflict.Deletion
        checklists.changeText(id, "a", seen = "Socks", text = "Wool socks")
        assertEquals(TextResult.CHANGED_MEANWHILE, checklists.deleteEntry(id, "a", seen))
        assertEquals(listOf("Wool socks", "Book"), texts(id))
    }

    @Test
    fun `versions of a newer App are marked and stay`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = "due", content = "7")
        addVersion(id, "v-2", entryId = null, field = null, content = "{}")
        addVersion(id, "v-3", entryId = "b", field = "text", content = "[".repeat(200_000))
        assertEquals(listOf("v-2", "v-1", "v-3"), conflicts(id).map { (it as ChecklistConflict.Unreadable).versionIds.single() })
    }

    @Test
    fun `a decision on something that changed meanwhile is not saved`() = runBlocking {
        val id = receivedTrip()
        addVersion(id, "v-1", entryId = "a", field = "text", content = "\"Boots\"")
        val seen = conflicts(id).single() as ChecklistConflict.Texts
        addVersion(id, "v-2", entryId = "a", field = "text", content = "\"Hat\"")
        assertEquals(TextResult.CHANGED_MEANWHILE, checklists.chooseText(id, seen, "Boots"))
        assertEquals("Socks", texts(id).first())
        assertEquals(0, items.waitingCount.first())
        assertEquals(2, conflicts(id).single().versionIds.size)
    }
}
