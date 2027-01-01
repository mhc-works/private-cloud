package mhc.privatecloud.logic

import mhc.privatecloud.api.models.BackupProvider

// The same limits as in the Core (core/migrations/0003_backup.sql), so that a typing mistake shows before it reaches the Core.

val KEEP_DAYS = 1..366
val KEEP_WEEKS = 0..520
val KEEP_MONTHS = 0..120

/** The typed number, or `null` if it is none of [range]. */
fun String.toNumberIn(range: IntRange): Int? = trim().toIntOrNull()?.takeIf { it in range }

/** Always https, with a host and perhaps a port. */
private const val HTTPS_ORIGIN = """https://[A-Za-z0-9.-]{1,253}(:[0-9]{1,5})?"""

private val HEALTHCHECKS_ADDRESS = Regex("""$HTTPS_ORIGIN(/[A-Za-z0-9._~/-]*)?""")
private const val HEALTHCHECKS_ADDRESS_LENGTH = 500

/** As the Core takes it (core/migrations/0006_healthchecks.sql). */
fun String.isHealthchecksAddress(): Boolean =
    trim().let { it.length <= HEALTHCHECKS_ADDRESS_LENGTH && HEALTHCHECKS_ADDRESS.matches(it) }

/** What the Admin enters for the access to the S3 provider. */
enum class ProviderField(internal val pattern: Regex) {
    /** Always https. A host is enough. */
    ENDPOINT(Regex(HTTPS_ORIGIN)),
    REGION(Regex("""[A-Za-z0-9-]{1,64}""")),
    BUCKET(Regex("""[A-Za-z0-9][A-Za-z0-9.-]{2,62}""")),
    FOLDER(Regex("""[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}(/[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}){0,3}""")),
    ACCESS_KEY_ID(Regex("""[A-Za-z0-9._+/=-]{1,255}""")),

    /** The Core never returns it, so every change needs it again. */
    SECRET_ACCESS_KEY(Regex("""[!-~]{1,255}""")),
}

/** The access to the provider while the Admin types it. No data class: its text would contain the secret key. */
class ProviderForm private constructor(private val texts: Map<ProviderField, String>) {
    /** Starts with the access that the Core has, or with the suggested folder if there is none. */
    constructor(current: BackupProvider?) : this(
        if (current == null) {
            mapOf(ProviderField.FOLDER to SUGGESTED_FOLDER)
        } else {
            mapOf(
                ProviderField.ENDPOINT to current.endpoint,
                ProviderField.REGION to current.region,
                ProviderField.BUCKET to current.bucket,
                ProviderField.FOLDER to current.folder,
                ProviderField.ACCESS_KEY_ID to current.accessKeyId,
            )
        },
    )

    fun text(field: ProviderField): String = texts[field].orEmpty()

    fun with(field: ProviderField, text: String) = ProviderForm(texts + (field to text))

    fun isValid(field: ProviderField): Boolean = field.pattern.matches(value(field))

    val isComplete: Boolean get() = ProviderField.entries.all(::isValid)

    internal val provider: BackupProvider
        get() = BackupProvider(
            endpoint = value(ProviderField.ENDPOINT),
            region = value(ProviderField.REGION),
            bucket = value(ProviderField.BUCKET),
            folder = value(ProviderField.FOLDER),
            accessKeyId = value(ProviderField.ACCESS_KEY_ID),
        )

    internal val secretAccessKey: String get() = value(ProviderField.SECRET_ACCESS_KEY)

    /** The address of a provider has the same form as that of a Core. */
    private fun value(field: ProviderField): String =
        if (field == ProviderField.ENDPOINT) CoreAddress.parse(text(field))?.baseUrl.orEmpty() else text(field).trim()

    private companion object {
        const val SUGGESTED_FOLDER = "private-cloud"
    }
}
