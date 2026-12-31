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

/** The recovery of a lost passkey with a Recovery Code, against a real HTTP server as the Core. */
class RecoveryTest {
    private val server = MockWebServer().apply { start() }
    private val sessions = MemorySessionStore("old-token")
    private val coreOptions = """{"rp":{"id":"core.example.org"},"user":{"id":"dQ","name":"Alex"},"challenge":"abc"}"""
    private val deviceAnswer = """{"id":"cred","response":{"attestationObject":"xyz"}}"""
    private val device = TestDevice(PasskeyAnswer.Given(deviceAnswer))

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun recover(code: String = "AAAA-AAAA-AAAA", passkeys: Passkeys = device, sessionStore: SessionStore = sessions) =
        runBlocking { PasskeyAccess(server.connection(), passkeys, sessionStore, "Pixel 9").recover(code) }

    @Test
    fun `a Recovery Code registers a new passkey and gives a Session`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"token":"new-token"}"""))

        assertEquals(SignInResult.SignedIn, recover("  abcd-efgh-jkmn "))

        assertEquals("new-token", sessions.token)
        val begin = server.takeRequest()
        assertEquals("POST /recovery/begin", begin.line())
        assertEquals(mapOf("code" to "abcd-efgh-jkmn"), begin.jsonFields())
        assertEquals(listOf(coreOptions), device.createOptions)
        val completion = server.takeRequest()
        assertEquals("POST /recovery/complete", completion.line())
        assertEquals(
            mapOf("ceremony" to "c-1", "answer" to deviceAnswer, "device_name" to "Pixel 9", "is_persistent" to "true"),
            completion.jsonFields(),
        )
    }

    @Test
    fun `a passkey for another domain is never created`() {
        val foreignOptions = listOf(
            """{"rpId":"core.example.org","rp":{"id":"real.example.org"},"challenge":"abc"}""",
            """{"rp":{"id":"core.example.org","x":1;id=real.example.org},"challenge":"abc"}""",
        )
        for (options in foreignOptions) {
            server.enqueue(ceremonyResponse(options))
            assertEquals(SignInResult.Failed(Failure.ForeignPasskeyDomain(TEST_ADDRESS)), recover(), options)
        }
        assertEquals(emptyList(), device.createOptions)
    }

    @Test
    fun `without a code nothing goes to the Core`() {
        assertEquals(SignInResult.Failed(Failure.CodeMissing), recover("   "))
        assertEquals(0, server.requestCount)
    }

    @Test
    fun `a wrong code keeps the old Session and does not ask the device`() {
        server.enqueue(errorResponse("invalid_code", 403))

        assertEquals(SignInResult.Failed(Failure.Rejected(ErrorCode.INVALID_CODE)), recover())

        assertEquals("old-token", sessions.token)
        assertEquals(emptyList(), device.createOptions)
    }

    @Test
    fun `cancelling on the device changes nothing`() {
        server.enqueue(ceremonyResponse(coreOptions))

        assertEquals(SignInResult.Cancelled, recover(passkeys = TestDevice(PasskeyAnswer.Cancelled)))

        assertEquals(1, server.requestCount)
        assertEquals("old-token", sessions.token)
    }

    @Test
    fun `every rejection has its own result`() {
        val expectedFailures = listOf(
            errorResponse("invalid_code", 403) to Failure.Rejected(ErrorCode.INVALID_CODE),
            errorResponse("unknown_ceremony", 400) to Failure.Rejected(ErrorCode.UNKNOWN_CEREMONY),
            errorResponse("passkey_rejected", 400) to Failure.Rejected(ErrorCode.PASSKEY_REJECTED),
            errorResponse("unavailable", 503) to Failure.Rejected(ErrorCode.UNAVAILABLE),
            errorResponse("invalid_input", 400) to Failure.Rejected(ErrorCode.INVALID_INPUT),
            proxyResponse(404) to Failure.HomeNetworkOnly(PasskeyPurpose.RECOVERY),
            proxyResponse(429) to Failure.TooManyRequests,
        )
        for ((response, expected) in expectedFailures) {
            server.enqueue(ceremonyResponse(coreOptions))
            server.enqueue(response)
            assertEquals(SignInResult.Failed(expected), recover())
        }
    }

    // The code may be used up and the old passkeys may be gone.
    @Test
    fun `a lost answer to the completion says that the passkey may be registered`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST))

        val expected = Failure.CompletionUnanswered(PasskeyPurpose.RECOVERY, Failure.Unreachable(TEST_ADDRESS))
        assertEquals(SignInResult.Failed(expected), recover())
        assertEquals("old-token", sessions.token)
    }

    @Test
    fun `a Session that the device cannot store is a failure without the token`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"token":"new-token"}"""))

        val result = recover(sessionStore = BrokenSessionStore())

        assertEquals(SignInResult.Failed(Failure.SessionNotStored(PasskeyPurpose.RECOVERY)), result)
        assertFalse(result.toString().contains("new-token"))
    }
}
