package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** The sign-in with an existing passkey, against a real HTTP server as the Core. */
class SignInTest {
    private val server = MockWebServer().apply { start() }
    private val sessions = MemorySessionStore()
    private val coreOptions =
        """{"rpId":"core.example.org","challenge":"abc","timeout":300000,"allowCredentials":[],"hints":null,"userVerification":"required"}"""
    private val deviceAnswer = """{"id":"cred","response":{"signature":"xyz","userHandle":"u"}}"""
    private val device = TestDevice(PasskeyAnswer.Given(deviceAnswer))

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun signIn(passkeys: Passkeys = device, deviceName: String? = "Pixel 9") =
        runBlocking { PasskeyAccess(server.connection(), passkeys, sessions, deviceName).signIn() }

    @Test
    fun `a passkey gives this device a Session`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(jsonResponse("""{"token":"new-token"}"""))

        assertEquals(SignInResult.SignedIn, signIn())

        assertEquals("new-token", sessions.token)
        assertEquals("POST /sign-in/begin", server.takeRequest().line())
        assertEquals(listOf(coreOptions), device.signInOptions)
        val completion = server.takeRequest()
        assertEquals("POST /sign-in/complete", completion.line())
        assertEquals(
            mapOf("ceremony" to "c-1", "answer" to deviceAnswer, "device_name" to "Pixel 9", "is_persistent" to "true"),
            completion.jsonFields(),
        )
    }

    // A foreign server could pass on the options of the real Core and use the answer to sign in there.
    @Test
    fun `a passkey of another domain is never asked for`() {
        val foreignOptions = listOf(
            """{"rpId":"real.example.org","challenge":"abc"}""",
            """{"rpId":"real.example.org","rp":{"id":"core.example.org"},"challenge":"abc"}""",
            """{"rpId":"core.example.org","rpId":"real.example.org","challenge":"abc"}""",
            """{"challenge":"abc"}""",
            // Other parsers read a second `rpId` here.
            """{"rpId":"core.example.org","x":1;rpId=real.example.org,"challenge":"abc"}""",
            """{"rpId":"core.example.org","x":[{"y":1;rpId=real.example.org}],"challenge":"abc"}""",
            "{",
        )
        for (options in foreignOptions) {
            server.enqueue(ceremonyResponse(options))
            assertEquals(SignInResult.Failed(Failure.ForeignPasskeyDomain(TEST_ADDRESS)), signIn(), options)
        }
        assertEquals(emptyList(), device.signInOptions)
        assertEquals(foreignOptions.size, server.requestCount)
        assertNull(sessions.token)
    }

    @Test
    fun `cancelling on the device changes nothing`() {
        server.enqueue(ceremonyResponse(coreOptions))

        assertEquals(SignInResult.Cancelled, signIn(TestDevice(PasskeyAnswer.Cancelled)))

        assertNull(sessions.token)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `every rejection has its own result and stores no Session`() {
        val expectedFailures = listOf(
            errorResponse("sign_in_rejected", 401) to Failure.Rejected(ErrorCode.SIGN_IN_REJECTED),
            errorResponse("unknown_ceremony", 400) to Failure.Rejected(ErrorCode.UNKNOWN_CEREMONY),
            errorResponse("invalid_input", 400) to Failure.Rejected(ErrorCode.INVALID_INPUT),
            errorResponse("unavailable", 503) to Failure.Rejected(ErrorCode.UNAVAILABLE),
            errorResponse("internal", 500) to Failure.Rejected(ErrorCode.INTERNAL),
            proxyResponse(429) to Failure.TooManyRequests,
            proxyResponse(404) to Failure.HttpError(TEST_ADDRESS, 404),
        )
        for ((response, expected) in expectedFailures) {
            server.enqueue(ceremonyResponse(coreOptions))
            server.enqueue(response)
            assertEquals(SignInResult.Failed(expected), signIn())
        }
        assertNull(sessions.token)
    }

    @Test
    fun `an error code of a newer Core is a general failure, not a crash`() {
        server.enqueue(errorResponse("code_from_the_future", 418))

        assertEquals(SignInResult.Failed(Failure.UnknownErrorCode(418)), signIn())
    }

    @Test
    fun `a problem of the device is passed on`() {
        server.enqueue(ceremonyResponse(coreOptions))

        val result = signIn(TestDevice(PasskeyAnswer.Failed(PasskeyProblem.NO_PASSKEY)))

        assertEquals(SignInResult.Failed(Failure.Device(PasskeyProblem.NO_PASSKEY)), result)
    }

    @Test
    fun `a lost answer to the completion says what may have happened`() {
        server.enqueue(ceremonyResponse(coreOptions))
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST))

        val expected = Failure.CompletionUnanswered(PasskeyPurpose.SIGN_IN, Failure.Unreachable(TEST_ADDRESS))
        assertEquals(SignInResult.Failed(expected), signIn())
    }

    // The Core accepts at most 64 characters: a long name must never make the sign-in fail.
    @Test
    fun `the device name is sent as the Core accepts it`() {
        val expectedNames = mapOf(
            "  My\u0000 Pixel\n " to "My Pixel",
            "😀".repeat(70) to "😀".repeat(64),
            " \n" to "null",
            null to "null",
        )
        for ((deviceName, expected) in expectedNames) {
            server.enqueue(ceremonyResponse(coreOptions))
            server.enqueue(jsonResponse("""{"token":"new-token"}"""))
            signIn(deviceName = deviceName)
            server.takeRequest()
            assertEquals(expected, server.takeRequest().jsonFields()["device_name"])
        }
    }
}
