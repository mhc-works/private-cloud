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

/**
 * The answer of the device to the options of this Core, for every ceremony. Without an answer [stop] gets the reason, or
 * `null` if the User cancelled. A confirmation uses an existing passkey, like the sign-in.
 */
internal suspend inline fun CoreConnection.askForPasskey(
    optionsJson: String,
    purpose: PasskeyPurpose,
    askDevice: (optionsJson: String) -> PasskeyAnswer,
    stop: (Failure?) -> Nothing,
): String {
    val options = optionsForDomain(optionsJson, purpose, relyingPartyId) ?: stop(Failure.ForeignPasskeyDomain(address))
    return when (val answer = askDevice(options)) {
        is PasskeyAnswer.Given -> answer.answerJson
        PasskeyAnswer.Cancelled -> stop(null)
        is PasskeyAnswer.Failed -> stop(Failure.Device(answer.problem))
    }
}

/**
 * The options, if they ask for a passkey of this domain, otherwise `null`. Android checks only that the domain in the
 * options knows this App. A foreign server could therefore pass on the options of the real Core and use the answer to
 * sign in there. The device gets the parsed options, so it cannot read them differently from this check.
 */
private fun optionsForDomain(optionsJson: String, purpose: PasskeyPurpose, domain: String): String? {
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
private fun JsonElement.isStrictJson(): Boolean = when (this) {
    is JsonObject -> values.all { it.isStrictJson() }
    is JsonArray -> all { it.isStrictJson() }
    JsonNull -> true
    is JsonPrimitive -> isString || booleanOrNull != null || JSON_NUMBER.matches(content)
}
