package mhc.privatecloud.logic

/** Why an input is not an address of a Core. */
enum class AddressProblem { EMPTY, NOT_ENCRYPTED, NOT_A_HOST }

sealed interface AddressCheck {
    data class Valid(val address: CoreAddress) : AddressCheck
    data class Invalid(val problem: AddressProblem) : AddressCheck
}

/** Address of the Core: a host with an optional port, always over https (ADR 0014). */
@ConsistentCopyVisibility
data class CoreAddress private constructor(val text: String) {
    val baseUrl: String get() = "$HTTPS$text"

    companion object {
        private const val HTTPS = "https://"
        private const val HTTP = "http://"
        private val HOST_WITH_PORT = Regex("""[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:[0-9]{1,5})?""")

        fun check(input: String): AddressCheck {
            val trimmed = input.trim()
            if (trimmed.isEmpty()) return AddressCheck.Invalid(AddressProblem.EMPTY)
            if (trimmed.startsWith(HTTP, ignoreCase = true)) return AddressCheck.Invalid(AddressProblem.NOT_ENCRYPTED)
            val host = (if (trimmed.startsWith(HTTPS, ignoreCase = true)) trimmed.substring(HTTPS.length) else trimmed).trimEnd('/')
            if (!HOST_WITH_PORT.matches(host)) return AddressCheck.Invalid(AddressProblem.NOT_A_HOST)
            return AddressCheck.Valid(CoreAddress(host.lowercase()))
        }

        /** The address in a stored or configured value; `null` if there is none or it is invalid. */
        fun parse(value: String?): CoreAddress? = (value?.let(::check) as? AddressCheck.Valid)?.address
    }
}
