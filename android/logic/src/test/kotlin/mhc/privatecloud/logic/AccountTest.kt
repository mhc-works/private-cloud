package mhc.privatecloud.logic

import androidx.room.useWriterConnection
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import java.time.OffsetDateTime
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** What the App does with the Session of this device, against a real HTTP server as the Core. */
class AccountTest {
    private val server = MockWebServer().apply { start() }
    private val sessions = MemorySessionStore("my-token")
    private val database = memoryDatabase()
    private val items = LocalItems(database)
    private val checklists = Checklists(items, onChange = {})
    private val account = Account(server.connection(), sessions, items)

    private val notSignedIn = errorResponse("not_signed_in", 401)
    private val disconnect = MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AT_START)
    private val me = jsonResponse("""{"id":"u-1","name":"Alex","role":"admin"}""")

    @AfterTest
    fun stopServer() = server.shutdown()

    @Test
    fun `the overview names the User and the devices with their last use`() {
        server.enqueue(me)
        server.enqueue(
            jsonResponse(
                """[{"id":"s-2","device_name":"Tablet","created_at":"2026-11-01T08:00:00Z","last_used_at":"2026-11-14T09:30:00Z","is_current":true},
                   {"id":"s-1","device_name":null,"created_at":"2026-10-01T08:00:00Z","last_used_at":"2026-11-13T20:00:00Z","is_current":false}]""",
            ),
        )

        val expected = Overview(
            userName = "Alex",
            isAdmin = true,
            devices = listOf(
                Device("s-2", "Tablet", OffsetDateTime.parse("2026-11-14T09:30:00Z"), isCurrent = true),
                Device("s-1", null, OffsetDateTime.parse("2026-11-13T20:00:00Z"), isCurrent = false),
            ),
        )
        assertEquals(AccountResult.Ok(expected), runBlocking { account.overview() })
        for (path in listOf("/me", "/sessions")) {
            val request = server.takeRequest()
            assertEquals("GET $path", request.line())
            assertEquals("Bearer my-token", request.getHeader("Authorization"))
        }
    }

    @Test
    fun `the overview says who is not the Admin`() {
        server.enqueue(jsonResponse("""{"id":"u-2","name":"Kim","role":"user"}"""))
        server.enqueue(jsonResponse("[]"))

        assertEquals(AccountResult.Ok(Overview("Kim", isAdmin = false, devices = emptyList())), runBlocking { account.overview() })
    }

    @Test
    fun `a Session that ended is forgotten`() {
        server.enqueue(notSignedIn)
        assertEquals(AccountResult.SessionEnded, runBlocking { account.overview() })
        assertNull(sessions.token)

        // Also if it ends between the two requests.
        sessions.token = "my-token"
        server.enqueue(me)
        server.enqueue(notSignedIn)
        assertEquals(AccountResult.SessionEnded, runBlocking { account.overview() })
        assertNull(sessions.token)
    }

    @Test
    fun `without a Session the App asks nothing`() {
        sessions.token = null

        assertEquals(AccountResult.SessionEnded, runBlocking { account.overview() })
        assertEquals(0, server.requestCount)
    }

    @Test
    fun `the Session stays if the Core cannot answer`() {
        val expectedFailures = listOf(
            disconnect to Failure.Unreachable(TEST_ADDRESS),
            errorResponse("unavailable", 503) to Failure.Rejected(ErrorCode.UNAVAILABLE),
            proxyResponse(429) to Failure.TooManyRequests,
        )
        for ((response, expected) in expectedFailures) {
            server.enqueue(response)
            assertEquals(AccountResult.Failed(expected), runBlocking { account.overview() })
        }
        assertEquals("my-token", sessions.token)
    }

    // The host of another server gets the request, but never the token.
    @Test
    fun `a redirect does not carry the token to another host`() {
        val otherServer = MockWebServer().apply { start() }
        try {
            server.enqueue(MockResponse().setResponseCode(302).setHeader("Location", otherServer.url("/me")))
            otherServer.enqueue(notSignedIn)

            runBlocking { account.overview() }

            assertNull(otherServer.takeRequest().getHeader("Authorization"))
        } finally {
            otherServer.shutdown()
        }
    }

    @Test
    fun `signing out ends the Session in the Core and forgets it`() {
        server.enqueue(MockResponse().setResponseCode(204))

        assertEquals(AccountResult.Ok(Unit), runBlocking { account.signOut() })

        assertNull(sessions.token)
        val request = server.takeRequest()
        assertEquals("POST /sign-out", request.line())
        assertEquals("Bearer my-token", request.getHeader("Authorization"))
    }

    @Test
    fun `signing out deletes the Items of the User, also those that wait for the Sync`() = runBlocking {
        items.claim(LocalOwner("core.example.org", "u-1", fingerprint("my-token")))
        checklists.create("Trip")

        server.enqueue(disconnect)
        account.signOut()
        assertEquals(1, checklists.all.first().size, "without an answer of the Core everything stays")

        server.enqueue(MockResponse().setResponseCode(204))
        account.signOut()
        assertEquals(emptyList(), checklists.all.first())
        assertEquals(0, items.waitingCount.first())
        assertNull(checklists.create("too late"), "nobody owns a new Item")
    }

    @Test
    fun `signing out forgets the Session even if the Items cannot be deleted`() = runBlocking {
        items.claim(LocalOwner("core.example.org", "u-1", fingerprint("my-token")))
        database.useWriterConnection { connection -> connection.usePrepared("DROP TABLE items") { it.step() } }
        server.enqueue(MockResponse().setResponseCode(204))

        assertEquals(AccountResult.Failed(Failure.StorageFailed), account.signOut())
        assertNull(sessions.token)
    }

    // The User can leave the device to the previous User, whose changes still wait.
    @Test
    fun `signing out keeps the Items of a User who never belonged to this Session`() = runBlocking {
        items.claim(LocalOwner("core.example.org", "u-2", fingerprint("previous-token")))
        checklists.create("Trip")
        server.enqueue(MockResponse().setResponseCode(204))

        account.signOut()

        assertEquals(1, items.waitingCount.first())
    }

    @Test
    fun `signing out with an ended Session forgets it too`() {
        server.enqueue(notSignedIn)

        assertEquals(AccountResult.SessionEnded, runBlocking { account.signOut() })
        assertNull(sessions.token)
    }

    // The Session is still valid in the Core, so the App says so instead of signing out silently.
    @Test
    fun `signing out without a connection keeps the Session`() {
        server.enqueue(disconnect)

        assertEquals(AccountResult.Failed(Failure.Unreachable(TEST_ADDRESS)), runBlocking { account.signOut() })
        assertEquals("my-token", sessions.token)
    }

    @Test
    fun `another device can be signed out`() {
        server.enqueue(MockResponse().setResponseCode(204))

        assertEquals(AccountResult.Ok(Unit), runBlocking { account.signOutDevice("s-1") })

        assertEquals("DELETE /sessions/s-1", server.takeRequest().line())
        assertEquals("my-token", sessions.token)
    }

    @Test
    fun `a device that is already signed out is no failure`() {
        server.enqueue(errorResponse("unknown_session", 404))

        assertEquals(AccountResult.Ok(Unit), runBlocking { account.signOutDevice("s-1") })
    }

    @Test
    fun `signing out a device with an ended Session forgets the Session`() {
        server.enqueue(notSignedIn)

        assertEquals(AccountResult.SessionEnded, runBlocking { account.signOutDevice("s-1") })
        assertNull(sessions.token)
    }
}
