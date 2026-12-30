package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockWebServer
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** The start of the App with a stored Session, in the steps of the home screen. The Core is a real HTTP server. */
class AppStartTest {
    private val server = MockWebServer().apply { start() }

    @AfterTest
    fun stopServer() = server.shutdown()

    // Ended on another device, replaced by a recovery, or 90 days without use.
    @Test
    fun `a stored Session that the Core rejects leads to the sign-in with a reason`() {
        val sessions = MemorySessionStore("old-token")
        val flow =
            HomeFlow(MemoryAddressStore(address("core.example.org")), sessions, defaultAddress = null) { CoreState.Ok(isSetupOpen = false) }
        server.enqueue(errorResponse("not_signed_in", 401))

        val started = flow.start()
        assertEquals(HomeSection.ACCOUNT, started.section)
        val loaded = flow.loaded(started, runBlocking { flow.load(started.address) })
        val view = flow.overviewLoaded(
            loaded,
            runBlocking {
                Account(server.connection(), sessions, LocalItems(memoryDatabase())).overview()
            },
        )

        assertEquals(HomeSection.SIGN_IN, view.section)
        assertEquals(Failure.SessionEnded, view.signIn.failure)
        assertNull(sessions.token)
        assertEquals("Bearer old-token", server.takeRequest().getHeader("Authorization"))
    }
}
