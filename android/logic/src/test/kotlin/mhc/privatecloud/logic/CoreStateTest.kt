package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals

/** The status of the Core, against a real HTTP server. */
class CoreStateTest {
    private val server = MockWebServer().apply { start() }

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun state(core: CoreConnection = server.connection()) = runBlocking { coreState(core) }

    @Test
    fun `a working Core tells whether the Setup is open`() {
        for ((setup, isSetupOpen) in mapOf("completed" to false, "open" to true, "unknown" to false)) {
            server.enqueue(jsonResponse("""{"status":"ok","database":"reachable","setup":"$setup"}"""))
            assertEquals(CoreState.Ok(isSetupOpen), state())
            assertEquals("GET /status", server.takeRequest().line())
        }
    }

    @Test
    fun `a degraded Core tells whether its database is reachable`() {
        for ((database, isDatabaseReachable) in mapOf("unreachable" to false, "reachable" to true)) {
            server.enqueue(jsonResponse("""{"status":"degraded","database":"$database","setup":"unknown"}"""))
            assertEquals(CoreState.Degraded(isDatabaseReachable), state())
        }
    }

    @Test
    fun `nobody listens`() {
        val core = server.connection()
        server.shutdown()

        assertEquals(CoreState.Unreachable(Failure.Unreachable(TEST_ADDRESS)), state(core))
    }

    @Test
    fun `the Core answers too late`() {
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.NO_RESPONSE))

        assertEquals(CoreState.Unreachable(Failure.TimedOut(TEST_ADDRESS)), state(server.connection(timeoutMilliseconds = 300)))
    }

    @Test
    fun `the proxy does not reach the Core`() {
        server.enqueue(jsonResponse("{}", status = 502))

        assertEquals(CoreState.Unreachable(Failure.HttpError(TEST_ADDRESS, 502)), state())
    }

    @Test
    fun `an answer outside the contract is not a crash`() {
        val unusableResponses = listOf(
            jsonResponse("<html>no API</html>"),
            jsonResponse(""),
            jsonResponse("""{"status":"from_the_future","database":"reachable","setup":"open"}"""),
            proxyResponse(200),
        )
        for (response in unusableResponses) {
            server.enqueue(response)
            assertEquals(CoreState.Unreachable(Failure.UnexpectedAnswer(TEST_ADDRESS)), state())
        }
    }
}
