package mhc.privatecloud.logic

import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import mhc.privatecloud.api.models.BeginRecoveryRequest
import mhc.privatecloud.api.models.BeginSetupRequest
import mhc.privatecloud.api.models.CompleteRegistrationRequest
import mhc.privatecloud.api.models.CompleteSignInRequest
import mhc.privatecloud.api.models.SessionToken
import java.net.HttpURLConnection.HTTP_NOT_FOUND

/** What the device answers when the App asks it for a passkey. */
sealed interface PasskeyAnswer {
    /** `answerJson` is the WebAuthn answer, unchanged for the Core. */
    data class Given(val answerJson: String) : PasskeyAnswer

    /** The User closed the dialog of the device. */
    data object Cancelled : PasskeyAnswer
    data class Failed(val problem: PasskeyProblem) : PasskeyAnswer
}

/** Port to the passkeys of the device; the App uses the Credential Manager of Android. The options come from the Core. */
interface Passkeys {
    /** Creates a new passkey. */
    suspend fun create(optionsJson: String): PasskeyAnswer

    /** Offers an existing passkey. */
    suspend fun signIn(optionsJson: String): PasskeyAnswer
}

/** Port to the token of the Session; the App protects it with the Android keystore. */
interface SessionStore {
    /** Token of the Session of this device, or `null` if there is none. */
    fun read(): String?
    fun write(token: String)
    fun clear()
}

sealed interface SignInResult {
    /** This device has a Session. */
    data object SignedIn : SignInResult

    /** The User cancelled on the device; nothing happened. */
    data object Cancelled : SignInResult
    data class Failed(val failure: Failure) : SignInResult
}

/** The three ways to a Session: Setup, sign-in and recovery. `deviceName` names this device in the device list. */
class PasskeyAccess(
    private val core: CoreConnection,
    private val passkeys: Passkeys,
    private val sessions: SessionStore,
    deviceName: String?,
) {
    private val deviceName = acceptedDeviceName(deviceName)

    /** Creates the first User of a fresh Core with a Setup Code. */
    suspend fun setUp(name: String, code: String): SignInResult {
        val userName = name.trim()
        val setupCode = code.trim()
        return when {
            userName.isEmpty() -> SignInResult.Failed(Failure.NameMissing)
            userName.characterCount() > MAXIMUM_USER_NAME_LENGTH -> SignInResult.Failed(Failure.NameTooLong(MAXIMUM_USER_NAME_LENGTH))
            setupCode.isEmpty() -> SignInResult.Failed(Failure.CodeMissing)
            else -> performCeremony(
                PasskeyPurpose.SETUP,
                begin = core.request { api ->
                    api.beginSetup(BeginSetupRequest(name = userName, code = setupCode)).let { Ceremony(it.ceremony, it.options) }
                },
                askDevice = passkeys::create,
                complete = { ceremony, answer -> core.request { it.completeSetup(registration(ceremony, answer)) } },
            )
        }
    }

    /** Signs in with an existing passkey. */
    suspend fun signIn(): SignInResult = performCeremony(
        PasskeyPurpose.SIGN_IN,
        begin = core.request { api -> api.beginSignIn().let { Ceremony(it.ceremony, it.options) } },
        askDevice = passkeys::signIn,
        complete = { ceremony, answer ->
            core.request { it.completeSignIn(CompleteSignInRequest(ceremony = ceremony, answer = answer, deviceName = deviceName)) }
        },
    )

    /** Replaces a lost passkey with a Recovery Code. All previous passkeys and Sessions of the User end. */
    suspend fun recover(code: String): SignInResult {
        val recoveryCode = code.trim()
        if (recoveryCode.isEmpty()) return SignInResult.Failed(Failure.CodeMissing)
        return performCeremony(
            PasskeyPurpose.RECOVERY,
            begin = core.request { api ->
                api.beginRecovery(BeginRecoveryRequest(code = recoveryCode)).let { Ceremony(it.ceremony, it.options) }
            },
            askDevice = passkeys::create,
            complete = { ceremony, answer -> core.request { it.completeRecovery(registration(ceremony, answer)) } },
        )
    }

    private class Ceremony(val id: String, val options: String)

    private fun registration(ceremony: String, answer: String) =
        CompleteRegistrationRequest(ceremony = ceremony, answer = answer, deviceName = deviceName)

    private suspend fun performCeremony(
        purpose: PasskeyPurpose,
        begin: CoreAnswer<Ceremony>,
        askDevice: suspend (optionsJson: String) -> PasskeyAnswer,
        complete: suspend (ceremony: String, answerJson: String) -> CoreAnswer<SessionToken>,
    ): SignInResult {
        val ceremony = when (begin) {
            is CoreAnswer.Ok -> begin.value
            is CoreAnswer.Failed -> return SignInResult.Failed(begin.failure.forPurpose(purpose))
        }
        val options = optionsForDomain(ceremony.options, purpose, core.relyingPartyId)
            ?: return SignInResult.Failed(Failure.ForeignPasskeyDomain(core.address))
        val answerJson = when (val answer = askDevice(options)) {
            is PasskeyAnswer.Given -> answer.answerJson
            PasskeyAnswer.Cancelled -> return SignInResult.Cancelled
            is PasskeyAnswer.Failed -> return SignInResult.Failed(Failure.Device(answer.problem))
        }
        val session = when (val completion = complete(ceremony.id, answerJson)) {
            is CoreAnswer.Ok -> completion.value
            is CoreAnswer.Failed -> {
                val failure = completion.failure.forPurpose(purpose)
                return SignInResult.Failed(if (completion.status == null) Failure.CompletionUnanswered(purpose, failure) else failure)
            }
        }
        return try {
            sessions.write(session.token)
            SignInResult.SignedIn
        } catch (e: Exception) {
            // The keystore can refuse. The text of the exception stays here: it could name the token.
            SignInResult.Failed(Failure.SessionNotStored(purpose))
        }
    }

    private companion object {
        /** Same limits as in the Core. */
        const val MAXIMUM_USER_NAME_LENGTH = 64
        const val MAXIMUM_DEVICE_NAME_LENGTH = 64

        /**
         * The options, if they ask for a passkey of this domain, otherwise `null`. Android checks only that the domain in the
         * options knows this App. A foreign server could therefore pass on the options of the real Core and use the answer to
         * sign in there. The device gets the parsed options, so it cannot read them differently from this check.
         */
        fun optionsForDomain(optionsJson: String, purpose: PasskeyPurpose, domain: String): String? {
            val options = try {
                Json.parseToJsonElement(optionsJson) as? JsonObject
            } catch (e: SerializationException) {
                null
            }
            val relyingPartyId = when (purpose) {
                PasskeyPurpose.SIGN_IN -> options?.get("rpId")
                PasskeyPurpose.SETUP, PasskeyPurpose.RECOVERY -> (options?.get("rp") as? JsonObject)?.get("id")
            }
            return options?.takeIf { it.isStrictJson() && (relyingPartyId as? JsonPrimitive)?.contentOrNull == domain }?.toString()
        }

        private val JSON_NUMBER = Regex("""-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?""")

        /** The parser also accepts text without quotation marks and writes it back unchanged; Android could read it as more fields. */
        fun JsonElement.isStrictJson(): Boolean = when (this) {
            is JsonObject -> values.all { it.isStrictJson() }
            is JsonArray -> all { it.isStrictJson() }
            JsonNull -> true
            is JsonPrimitive -> isString || booleanOrNull != null || JSON_NUMBER.matches(content)
        }

        /** Outside the home network the proxy answers Setup and recovery with a plain 404. */
        fun Failure.forPurpose(purpose: PasskeyPurpose): Failure =
            if (purpose != PasskeyPurpose.SIGN_IN && this is Failure.HttpError && status == HTTP_NOT_FOUND) {
                Failure.HomeNetworkOnly(purpose)
            } else {
                this
            }

        /** Counts code points like the Core, not UTF-16 units: an emoji is one character. */
        fun String.characterCount() = codePointCount(0, length)

        /** The name as the Core accepts it, so that a sign-in never fails because of it; `null` if nothing is left. */
        fun acceptedDeviceName(name: String?): String? {
            val printable = name.orEmpty().filterNot(Char::isISOControl).trim()
            val end = printable.offsetByCodePoints(0, minOf(MAXIMUM_DEVICE_NAME_LENGTH, printable.characterCount()))
            return printable.substring(0, end).trim().ifEmpty { null }
        }
    }
}
