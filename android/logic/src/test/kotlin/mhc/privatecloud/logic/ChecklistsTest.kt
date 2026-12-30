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
    fun signIn() = runBlocking<Unit> { items.claim(address("core.example.org"), "u-1", fingerprint("token")) }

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
        checklists.delete(id)
        assertEquals(emptyList(), checklists.all.first())
        assertEquals(1, items.waitingCount.first(), "the Core learns of the deletion")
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
            checklists.delete(id)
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
}
