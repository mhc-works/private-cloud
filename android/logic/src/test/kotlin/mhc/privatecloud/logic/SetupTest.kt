package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

/** The Setup of a fresh Core, against a real HTTP server as the Core. */
class SetupTest {
    private val server = MockWebServer().apply { start() }
    private val sessions = MemorySessionStore()
    private val coreOptions = """{"rp":{"id":"core.example.org"},"challenge":"abc"}"""
    private val deviceAnswer = """{"id":"cred","response":{"attestationObject":"xyz"}}"""
    private val device = TestDevice(PasskeyAnswer.Given(deviceAnswer))
    private val cancellingDevice = TestDevice(PasskeyAnswer.Cancelled)

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun setUp(
        name: String = "Alex",
        code: String = "abcd-efgh-jkmn",
        passkeys: Passkeys = device,
        sessionStore: SessionStore = sessions,
        core: CoreConnection = server.connection(),
    ) = runBlocking { PasskeyAccess(core, passkeys, sessionStore, "Pixel 9").setUp(name, code) }

    @Test
    fun `the first User gets a passkey and a Session`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"token":"secret-token"}"""))

        assertEquals(SignInResult.SignedIn, setUp(name = " Alex ", code = " abcd-efgh-jkmn "))

        assertEquals("secret-token", sessions.token)
        val begin = server.takeRequest()
        assertEquals("POST /setup/begin", begin.line())
        assertEquals(mapOf("name" to "Alex", "code" to "abcd-efgh-jkmn"), begin.jsonFields())
        assertEquals(listOf(coreOptions), device.createOptions)
        val completion = server.takeRequest()
        assertEquals("POST /setup/complete", completion.line())
        assertEquals(
            mapOf("ceremony" to "c-1", "answer" to deviceAnswer, "device_name" to "Pixel 9", "is_persistent" to "true"),
            completion.jsonFields(),
        )
    }

    @Test
    fun `without name or code nothing goes to the Core`() {
        assertEquals(SignInResult.Failed(Failure.NameMissing), setUp(name = "  "))
        assertEquals(SignInResult.Failed(Failure.CodeMissing), setUp(code = " "))
        assertEquals(0, server.requestCount)
    }

    // The Core counts characters (code points), not UTF-16 units: 64 emoji are 64 characters.
    @Test
    fun `the length of the name counts characters like the Core`() {
        server.enqueue(ceremonyResponse(coreOptions))

        assertEquals(SignInResult.Cancelled, setUp(name = "😀".repeat(64), passkeys = cancellingDevice))
        assertEquals(SignInResult.Failed(Failure.NameTooLong(64)), setUp(name = "😀".repeat(65)))
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `a rejected begin does not ask the device`() {
        val expectedFailures = listOf(
            errorResponse("invalid_code", 403) to Failure.Rejected(ErrorCode.INVALID_CODE),
            errorResponse("setup_completed", 409) to Failure.Rejected(ErrorCode.SETUP_COMPLETED),
            errorResponse("unavailable", 503) to Failure.Rejected(ErrorCode.UNAVAILABLE),
            // A 404 of the Core itself has nothing to do with the home network.
            errorResponse("unknown_operation", 404) to Failure.Rejected(ErrorCode.UNKNOWN_OPERATION),
            // The proxy hides the Setup outside the home network.
            proxyResponse(404) to Failure.HomeNetworkOnly(PasskeyPurpose.SETUP),
        )
        for ((response, expected) in expectedFailures) {
            server.enqueue(response)
            assertEquals(SignInResult.Failed(expected), setUp())
        }
        assertEquals(emptyList(), device.createOptions)
        assertNull(sessions.token)
    }

    @Test
    fun `cancelling on the device sends and stores nothing`() {
        server.enqueue(ceremonyResponse(coreOptions))

        assertEquals(SignInResult.Cancelled, setUp(passkeys = cancellingDevice))

        assertEquals(1, server.requestCount)
        assertNull(sessions.token)
    }

    @Test
    fun `a problem of the device is passed on`() {
        server.enqueue(ceremonyResponse(coreOptions))

        val result = setUp(passkeys = TestDevice(PasskeyAnswer.Failed(PasskeyProblem.NO_PROVIDER)))

        assertEquals(SignInResult.Failed(Failure.Device(PasskeyProblem.NO_PROVIDER)), result)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `a rejected completion stores no Session`() {
        val expectedFailures = listOf(
            errorResponse("passkey_rejected", 400) to ErrorCode.PASSKEY_REJECTED,
            errorResponse("setup_completed", 409) to ErrorCode.SETUP_COMPLETED, // another device was faster
        )
        for ((response, expected) in expectedFailures) {
            server.enqueue(ceremonyResponse(coreOptions))
            server.enqueue(response)
            assertEquals(SignInResult.Failed(Failure.Rejected(expected)), setUp())
        }
        assertNull(sessions.token)
    }

    @Test
    fun `a Core that does not answer is named`() {
        val core = server.connection()
        server.shutdown()

        assertEquals(SignInResult.Failed(Failure.Unreachable(TEST_ADDRESS)), setUp(core = core))
    }

    @Test
    fun `an unusable answer to the completion says that the User may exist`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"something":true}"""))

        val expected = Failure.CompletionUnanswered(PasskeyPurpose.SETUP, Failure.UnexpectedAnswer(TEST_ADDRESS))
        assertEquals(SignInResult.Failed(expected), setUp())
        assertNull(sessions.token)
    }

    @Test
    fun `a lost answer to the completion says that the User may exist and does not repeat the request`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST))
        server.enqueue(errorResponse("unknown_ceremony", 400))

        val expected = Failure.CompletionUnanswered(PasskeyPurpose.SETUP, Failure.Unreachable(TEST_ADDRESS))
        assertEquals(SignInResult.Failed(expected), setUp())
        assertEquals(2, server.requestCount)
        assertNull(sessions.token)
    }

    @Test
    fun `a lost answer to the begin means that nothing happened`() {
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST))

        assertEquals(SignInResult.Failed(Failure.Unreachable(TEST_ADDRESS)), setUp())
    }

    @Test
    fun `a Session that the device cannot store is a failure without the token`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"token":"secret-token"}"""))

        val result = setUp(sessionStore = BrokenSessionStore())

        assertEquals(SignInResult.Failed(Failure.SessionNotStored(PasskeyPurpose.SETUP)), result)
        assertFalse(result.toString().contains("secret-token"))
    }
}
