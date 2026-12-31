package mhc.privatecloud.logic

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.mockwebserver.SocketPolicy
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * The Sync against a real HTTP server with prepared answers, for what the real Core does not do on request: failures,
 * rejections and another User. TwoDevicesTest runs against the real Core.
 */
class SyncTest {
    private val server = MockWebServer().apply { start() }
    private val sessions = MemorySessionStore("token")
    private val addresses = MemoryAddressStore(address("core.example.org"))
    private val database = memoryDatabase()
    private val items = LocalItems(database)
    private val checklists = Checklists(items, onChange = {})
    private val sync = Sync(items, addresses, sessions) { server.connection() }

    /** The Revisions of every push. */
    private val pushes = mutableListOf<List<JsonObject>>()
    private var userId = "u-1"
    private var userName = "Alex"
    private val pushAnswers = ArrayDeque<(List<JsonObject>) -> MockResponse>()
    private var changesCount = 0
    private val changesAnswers = ArrayDeque<(RecordedRequest) -> MockResponse>()

    init {
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse = when (request.requestUrl!!.encodedPath) {
                "/me" -> jsonResponse("""{"id":"$userId","name":"$userName","role":"admin"}""")
                "/sync/push" -> {
                    val revisions = Json.parseToJsonElement(request.body.readUtf8()).jsonObject.getValue("revisions").jsonArray
                    pushes += revisions.map { it.jsonObject }
                    (pushAnswers.removeFirstOrNull() ?: ::accepted)(pushes.last())
                }
                "/sync/changes" -> {
                    changesCount++
                    (changesAnswers.removeFirstOrNull() ?: { changes() })(request)
                }
                "/sign-out" -> MockResponse().setResponseCode(204)
                else -> MockResponse().setResponseCode(500)
            }
        }
    }

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun JsonObject.text(field: String) = getValue(field).jsonPrimitive.content

    private fun answer(revisions: List<JsonObject>, rejection: String? = null): MockResponse {
        val outcome = if (rejection == null) """"accepted","rejection":null""" else """"rejected","rejection":"$rejection""""
        return jsonResponse("""{"results":[${revisions.joinToString { """{"revision_id":"${it.text("id")}","outcome":$outcome}""" }}]}""")
    }

    private fun accepted(revisions: List<JsonObject>) = answer(revisions)

    private fun changes(
        items: String = "",
        lastChange: Int = 1,
        hasMore: Boolean = false,
        reload: Boolean = false,
        dataState: String = DATA_STATE,
    ) = jsonResponse(
        """{"data_state":"$dataState","reload_required":$reload,"items":[$items],"last_change":$lastChange,"has_more":$hasMore,"new_field":1}""",
    )

    private fun item(id: String, title: String, module: String = "checklists", conflicts: String = "") =
        """{"id":"$id","module":"$module","item_type":"checklist","conflicts":[$conflicts],"revision":{"id":"$REVISION_ID",
           "parent_id":null,"merged_parent_id":null,"encoding":"json","content":"{\"title\":\"$title\",\"entries\":[]}",
           "deleted":false,"created_at":"2026-12-01T10:00:00Z"}}"""

    private val lost = MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST)

    private suspend fun titles() = checklists.all.first().map { it.title }

    private suspend fun waiting() = items.waitingCount.first()

    private suspend fun signedIn() = assertEquals(SyncResult.Done, sync.run())

    @Test
    fun `several changes without a network become one Revision`() = runBlocking {
        signedIn()
        val id = checkNotNull(checklists.create("Trip"))
        checklists.addEntry(id, "Passport")
        checklists.rename(id, seen = "Trip", title = "Rome")
        assertEquals(1, waiting())

        assertEquals(SyncResult.Done, sync.run())

        val revision = pushes.single().single()
        assertEquals(id, revision.text("item_id"))
        assertEquals(JsonNull, revision["parent_id"])
        assertTrue("Rome" in revision.text("content") && "Passport" in revision.text("content"))
        assertEquals(0, waiting())

        checklists.delete(id, seen = emptyList())
        sync.run()
        assertEquals("true", pushes.last().single().text("deleted"))
        assertEquals(revision["id"], pushes.last().single()["parent_id"])
        assertEquals(2, pushes.size)
    }

    // The Core ignores another content with an ID that it has, so the Revision must not change after it was sent once.
    @Test
    fun `after a lost answer the same Revision goes out again, and later changes become the next one`() = runBlocking {
        signedIn()
        val id = checkNotNull(checklists.create("Trip"))
        pushAnswers += { _ -> lost }
        assertEquals(SyncResult.Failed(Failure.Unreachable(TEST_ADDRESS)), sync.run())
        checklists.rename(id, seen = "Trip", title = "Rome")
        checklists.addEntry(id, "Passport")
        assertEquals(1, waiting(), "one Item waits, not two Revisions")

        assertEquals(SyncResult.Done, sync.run())

        val (first, second) = pushes.last()
        assertEquals(pushes.first().single(), first)
        assertEquals(first["id"], second["parent_id"])
        assertTrue("Rome" in second.text("content"))
        assertEquals(0, waiting())
    }

    @Test
    fun `a change during the Sync is neither lost nor overwritten`() = runBlocking {
        signedIn()
        val id = checkNotNull(checklists.create("Trip"))
        changesAnswers += { _ ->
            runBlocking { checklists.rename(id, seen = "Trip", title = "Rome") }
            changes(item(id, "Trip"))
        }

        assertEquals(SyncResult.Done, sync.run())
        assertEquals(listOf("Rome"), titles())
        assertEquals(1, waiting())

        sync.run()
        assertEquals(pushes.first().single()["id"], pushes.last().single()["parent_id"])
        assertEquals(0, waiting())
    }

    @Test
    fun `the device fetches page by page and remembers the last number`() = runBlocking {
        val since = mutableListOf<String?>()
        fun page(response: MockResponse): (RecordedRequest) -> MockResponse = {
            since += it.requestUrl!!.queryParameter("since")
            response
        }
        changesAnswers += page(changes(item(ITEM_ID, "Trip"), lastChange = 7, hasMore = true))
        changesAnswers += page(changes(item(OTHER_ITEM_ID, "of another Module", module = "notes"), lastChange = 9))
        changesAnswers += page(changes(lastChange = 9))
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(SyncResult.Done, sync.run())

        assertEquals(listOf<String?>("0", "7", "9"), since)
        assertEquals(listOf("Trip"), titles())
        assertEquals("notes", database.items().item(OTHER_ITEM_ID)?.module, "a later version of the App can show it")
    }

    @Test
    fun `an open Conflict is marked, and the decision names its version`() = runBlocking {
        val version = """{"id":"$OTHER_ITEM_ID","encoding":"json","content":"\"Rome\"","created_at":"2026-12-01T10:00:00Z"}"""
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip", conflicts = """{"entry_id":null,"field":"title","versions":[$version]}""")) }
        sync.run()
        val conflict = checklists.all.first().single().conflicts.single() as ChecklistConflict.Texts
        assertEquals("Rome", conflict.others.single().text)

        // The decision survives a lost answer and a rejection.
        checklists.chooseText(ITEM_ID, conflict, "Rome")
        pushAnswers += { _ -> lost }
        sync.run()
        checklists.addEntry(ITEM_ID, "Passport")
        pushAnswers += { answer(it, "too_many_conflicts") }
        sync.run()
        sync.run()
        val last = pushes.last().single()
        assertEquals(listOf(OTHER_ITEM_ID), last.getValue("resolves").jsonArray.map { it.jsonPrimitive.content })
        assertTrue("Passport" in last.text("content"))
    }

    @Test
    fun `a Conflict that another device decided disappears, and a sign-out deletes the versions`() = runBlocking {
        val version = """{"id":"$OTHER_ITEM_ID","encoding":"json","content":null,"created_at":"2026-12-01T10:00:00Z"}"""
        val open = item(ITEM_ID, "Trip", conflicts = """{"entry_id":null,"field":null,"versions":[$version]}""")
        changesAnswers += { _ -> changes(open) }
        sync.run()
        assertEquals(1, checklists.all.first().single().conflicts.size)
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip")) }
        sync.run()
        assertEquals(emptyList(), checklists.all.first().single().conflicts)

        changesAnswers += { _ -> changes(open) }
        sync.run()
        items.deleteAll()
        assertEquals(emptyList(), database.items().conflictVersionsOf(ITEM_ID))
    }

    // --- Session and User ---

    @Test
    fun `after an expired Session the same User sends what waits`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        pushAnswers += { _ -> errorResponse("not_signed_in", 401) }
        assertEquals(SyncResult.NoSession, sync.run())
        assertNull(sessions.token)
        assertEquals(1, waiting())
        assertEquals(SyncResult.NoSession, sync.run())

        sessions.token = "new-token"
        assertEquals(false, items.areOpenIn(sessions).first(), "nobody sees the Items before the Core named the User")
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(true, items.areOpenIn(sessions).first())
        assertEquals(listOf("Trip"), titles())
        assertEquals(0, waiting())
    }

    @Test
    fun `another User never gets or sends the Items of the previous one`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        sessions.token = "token-of-another-user"
        userId = "u-2"
        userName = "Robin"

        assertEquals(SyncResult.OtherUser(count = 1, successor = null), sync.run())
        assertEquals(false, items.areOpenIn(sessions).first())
        assertEquals(1, waiting())
        assertEquals(emptyList(), pushes)

        items.deleteAll() // the User agreed
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(emptyList(), titles())
        assertEquals(emptyList(), pushes)
    }

    @Test
    fun `without waiting changes another User simply replaces the previous one`() = runBlocking {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip")) }
        signedIn()
        assertEquals(listOf("Trip"), titles())
        sessions.token = "token-of-another-user"
        userId = "u-2"

        assertEquals(SyncResult.Done, sync.run())
        assertEquals(emptyList(), titles())
    }

    /** The device has synced everything, then the Core starts anew: another state of the data, another User ID. */
    private suspend fun coreStartsAnew() {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip"), lastChange = 5) }
        signedIn()
        sessions.token = "token-of-the-new-account"
        userId = "u-2"
        repeat(2) { changesAnswers += { _ -> changes(dataState = OTHER_DATA_STATE) } }
    }

    @Test
    fun `after a Setup of the Core from scratch the same person takes over the Items`() = runBlocking {
        coreStartsAnew()

        val question = sync.run() as SyncResult.OtherUser
        assertEquals(1, question.count)
        assertEquals(false, items.areOpenIn(sessions).first())
        assertEquals(listOf("Trip"), titles())
        assertEquals(emptyList(), pushes)

        items.takeOver(checkNotNull(question.successor))
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(true, items.areOpenIn(sessions).first())
        assertEquals(listOf("Trip"), titles())
        assertEquals(REVISION_ID, pushes.single().single().text("id"))
        assertEquals(0, waiting())
    }

    @Test
    fun `after a restore the Items of the same User wait before anybody can sign out`() = runBlocking {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip"), lastChange = 5) }
        signedIn()
        assertEquals(0, waiting())
        sessions.token = "new-token"
        changesAnswers += { _ -> changes(dataState = OTHER_DATA_STATE) }
        pushAnswers += { _ -> errorResponse("unavailable", 503) }

        assertTrue(sync.run() is SyncResult.Failed)
        assertEquals(true, items.areOpenIn(sessions).first())
        assertEquals(1, waiting())
        assertEquals(1, items.storedCount.first())
    }

    @Test
    fun `after a Setup of the Core from scratch another person can only delete the Items`() = runBlocking {
        val previousName = userName
        userName = "Robin"
        coreStartsAnew()
        userName = previousName

        assertEquals(SyncResult.OtherUser(count = 1, successor = null), sync.run())
        items.takeOver(LocalOwner("core.example.org", "u-2", fingerprint("token-of-the-new-account"), userName = previousName))
        assertEquals(false, items.areOpenIn(sessions).first())
        assertEquals(listOf("Trip"), titles())

        items.deleteAll() // the User agreed
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(emptyList(), titles())
        assertEquals(emptyList(), pushes)
    }

    @Test
    fun `a device that an older App signed in learns the name of its User`() = runBlocking {
        items.claim(LocalOwner("core.example.org", "u-1", fingerprint("token"), lastChange = 7))
        signedIn()
        assertEquals("Alex", database.items().owner()?.userName)
    }

    @Test
    fun `another address of the Core deletes the Items`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        items.deleteUnlessFrom(address("core.example.org"))
        assertEquals(1, waiting())
        items.deleteUnlessFrom(address("other.example.org"))
        assertEquals(0, waiting())
        assertEquals(emptyList(), titles())
    }

    @Test
    fun `a sign-out during the Sync leaves nothing behind`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        changesAnswers += { _ ->
            runBlocking { Account(server.connection(), sessions, items).signOut() }
            changes(item(ITEM_ID, "Trip"))
        }
        assertEquals(SyncResult.NoSession, sync.run())
        assertEquals(emptyList(), titles())
        assertNull(database.items().owner())
    }

    @Test
    fun `an ended Session hides the Items but keeps them for the next sign-in`() = runBlocking {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip")) }
        signedIn()
        assertEquals(listOf("Trip"), titles())
        changesAnswers += { _ -> errorResponse("not_signed_in", 401) }
        assertEquals(SyncResult.NoSession, sync.run())
        sessions.token = "new-token"
        assertEquals(false, items.areOpenIn(sessions).first())
        assertEquals(listOf("Trip"), titles())
    }

    @Test
    fun `a late 401 does not end a new Session`() = runBlocking {
        changesAnswers += { _ ->
            sessions.token = "new-token"
            errorResponse("not_signed_in", 401)
        }
        assertEquals(SyncResult.NoSession, sync.run())
        assertEquals("new-token", sessions.token)
    }

    // --- Rejections and a restored Core ---

    @Test
    fun `a rejected change stays and takes up later ones`() = runBlocking {
        signedIn()
        val id = checkNotNull(checklists.create("Trip"))
        pushAnswers += { answer(it, "too_many_conflicts") }
        assertEquals(SyncResult.Failed(Failure.ChangeRejected), sync.run())
        checklists.rename(id, seen = "Trip", title = "Rome")
        assertEquals(1, waiting())

        assertEquals(SyncResult.Done, sync.run())
        assertEquals(2, pushes.size)
        assertTrue("Rome" in pushes.last().single().text("content"))
        assertEquals(0, waiting())
    }

    @Test
    fun `a Core that lost a Revision gets everything again`() = runBlocking {
        signedIn()
        val lostId = checkNotNull(checklists.create("Trip"))
        val otherId = checkNotNull(checklists.create("Rome"))
        sync.run()
        val lostRevision = pushes.last().single { it.text("item_id") == lostId }
        val otherRevision = pushes.last().single { it.text("item_id") == otherId }
        checklists.addEntry(lostId, "Passport")
        pushAnswers += { answer(it, "unknown_parent") }

        assertEquals(SyncResult.Done, sync.run())

        val again = pushes.last().associateBy { it.text("item_id") }
        assertEquals(setOf(lostId, otherId), again.keys)
        assertTrue("Passport" in again.getValue(lostId).text("content"))
        assertEquals(otherRevision, again.getValue(otherId), "the Core ignores it if it has it")
        assertTrue(again.values.all { it["parent_id"] == JsonNull })
        assertTrue(again.getValue(lostId)["id"] != lostRevision["id"])
        assertEquals(0, waiting())
    }

    @Test
    fun `the device reloads if the Core asks for it, but not without end`() = runBlocking {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip"), lastChange = 50) }
        signedIn()
        changesAnswers += { _ -> changes(reload = true, lastChange = 0) }
        // The Core made this Revision itself and still has it.
        pushAnswers += { answer(it, "id_taken") }
        changesAnswers += { _ -> changes(item(ITEM_ID, "newer"), lastChange = 3) }
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(REVISION_ID, pushes.single().single().text("id"))
        assertEquals(listOf("newer"), titles())
        assertEquals(0, waiting())

        repeat(2) { changesAnswers += { _ -> changes(reload = true, lastChange = 0) } }
        assertEquals(SyncResult.Failed(Failure.UnexpectedAnswer("core.example.org")), sync.run())
    }

    @Test
    fun `a restored Core gets everything again although its numbers have caught up`() = runBlocking {
        changesAnswers += { _ -> changes(item(ITEM_ID, "Trip"), lastChange = 5) }
        signedIn()
        val since = mutableListOf<String?>()
        repeat(3) {
            changesAnswers += {
                since += it.requestUrl!!.queryParameter("since")
                changes(lastChange = 9, dataState = OTHER_DATA_STATE)
            }
        }

        assertEquals(SyncResult.Done, sync.run())
        assertEquals(listOf<String?>("5", "0"), since)
        assertEquals(REVISION_ID, pushes.single().single().text("id"))

        assertEquals(SyncResult.Done, sync.run())
        assertEquals("9", since.last(), "the device remembers the new state")
        assertEquals(1, pushes.size)
    }

    @Test
    fun `a change between a reload and its sending gets its own Revision`() = runBlocking {
        signedIn()
        changesAnswers += { _ -> changes(item(ITEM_ID, "old")) }
        sync.run()

        items.reload(fingerprint("token"), DATA_STATE)
        checklists.rename(ITEM_ID, seen = "old", title = "new")
        assertEquals(SyncResult.Done, sync.run())

        val (known, changed) = pushes.flatten()
        assertEquals(REVISION_ID, known.text("id"))
        assertTrue("old" in known.text("content"))
        assertEquals(REVISION_ID, changed.text("parent_id"))
        assertTrue("new" in changed.text("content"))
    }

    @Test
    fun `a Core without progress does not keep the App busy`() = runBlocking {
        signedIn()
        changesAnswers += { _ -> changes(lastChange = 1, hasMore = true) }
        assertEquals(SyncResult.Failed(Failure.UnexpectedAnswer("core.example.org")), sync.run())
    }

    @Test
    fun `large changes go out in several requests`() = runBlocking {
        signedIn()
        repeat(3) { checklists.addEntry(checkNotNull(checklists.create("Trip")), "x".repeat(200 * 1024)) }
        repeat(150) { checklists.create("small") }

        assertEquals(SyncResult.Done, sync.run())

        assertEquals(153, pushes.flatten().size)
        assertTrue(pushes.all { push -> push.size <= 100 && push.sumOf { it.text("content").length } <= 256 * 1024 })
        assertEquals(0, waiting())
    }

    @Test
    fun `the status names the last result`() = runBlocking {
        assertEquals(SyncStatus(), sync.status.value)
        changesAnswers += { _ ->
            assertTrue(sync.status.value.isRunning)
            errorResponse("unavailable", 503)
        }
        sync.run()
        val expected = SyncStatus(result = SyncResult.Failed(Failure.Rejected(ErrorCode.UNAVAILABLE)))
        assertEquals(expected, sync.status.value)
    }

    @Test
    fun `the summary tells no connection from a problem and stays while a Sync runs`() {
        fun failed(failure: Failure) = SyncStatus(result = SyncResult.Failed(failure))
        assertEquals(SyncSummary.WAITING, SyncStatus(isRunning = true).summary(waitingCount = 0))
        assertEquals(SyncSummary.DONE, SyncStatus(isRunning = true, result = SyncResult.Done).summary(waitingCount = 0))
        assertEquals(SyncSummary.WAITING, SyncStatus(result = SyncResult.Done).summary(waitingCount = 1))
        assertEquals(SyncSummary.OFFLINE, failed(Failure.Unreachable("core.example.org")).summary(waitingCount = 1))
        assertEquals(SyncSummary.WAITING, failed(Failure.HttpError("core.example.org", 502)).summary(waitingCount = 1))
        assertEquals(SyncSummary.PROBLEM, failed(Failure.HttpError("core.example.org", 404)).summary(waitingCount = 0))
        assertEquals(SyncSummary.PROBLEM, failed(Failure.ChangeRejected).summary(waitingCount = 1))
    }

    @Test
    fun `without a network the summary says so at once, until a Sync succeeds`() = runBlocking {
        signedIn()
        sync.networkChanged(isAvailable = false)
        assertEquals(SyncSummary.OFFLINE, sync.status.value.summary(waitingCount = 0))
        changesAnswers += { _ -> errorResponse("unavailable", 503) }
        sync.run()
        assertEquals(SyncSummary.OFFLINE, sync.status.value.summary(waitingCount = 0))
        sync.run()
        assertEquals(SyncSummary.DONE, sync.status.value.summary(waitingCount = 0))

        val rejected = SyncStatus(result = SyncResult.Failed(Failure.ChangeRejected), hasNetwork = false)
        assertEquals(SyncSummary.PROBLEM, rejected.summary(waitingCount = 1), "only the User can solve it")
    }

    @Test
    fun `quick requests become one Sync`() = runBlocking {
        val syncs = launch { sync.runRequests() }
        repeat(3) { sync.request() }
        sync.status.first { it.result != null }
        delay(700) // a second Sync would start after 500 ms
        syncs.cancel()
        assertEquals(1, changesCount)
    }

    @Test
    fun `the closed App syncs only what waits and tries again only when it can help`() = runBlocking {
        signedIn()
        assertEquals(false, sync.runForWaiting())
        assertEquals(1, changesCount)

        checklists.create("Trip")
        pushAnswers += { _ -> lost }
        assertEquals(true, sync.runForWaiting())
        pushAnswers += { revisions -> answer(revisions, "too_large") }
        assertEquals(false, sync.runForWaiting())
        assertEquals(1, waiting())
        assertEquals(false, sync.runForWaiting())
        assertEquals(0, waiting())
    }

    @Test
    fun `two Syncs at the same time send a change once`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        val syncs = List(2) { launch(Dispatchers.Default) { sync.run() } }
        syncs.joinAll()
        assertEquals(1, pushes.size)
    }

    @Test
    fun `a stopped Sync is no longer running and the next one sends the change`() = runBlocking {
        signedIn()
        checklists.create("Trip")
        val isAsked = CompletableDeferred<Unit>()
        pushAnswers += { _ ->
            isAsked.complete(Unit)
            lost
        }
        val stopped = launch(Dispatchers.Default) { sync.run() }
        isAsked.await()
        stopped.cancelAndJoin()
        assertEquals(false, sync.status.value.isRunning)
        assertEquals(SyncResult.Done, sync.run())
        assertEquals(0, waiting())
    }

    private companion object {
        const val ITEM_ID = "00000000-0000-4000-8000-000000000001"
        const val OTHER_ITEM_ID = "00000000-0000-4000-8000-000000000002"
        const val DATA_STATE = "00000000-0000-4000-8000-0000000000aa"
        const val OTHER_DATA_STATE = "00000000-0000-4000-8000-0000000000bb"
        const val REVISION_ID = "00000000-0000-4000-8000-0000000000ff"
    }
}
