package mhc.privatecloud.logic

import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import java.io.File
import java.util.concurrent.TimeUnit

/** The address that the failures name in the tests. The passkeys belong to its host, without the port. */
internal const val TEST_ADDRESS = "core.example.org:8443"

/** The logic talks to a real HTTP server; only the ports to the device are replaced. */
internal fun MockWebServer.connection(timeoutMilliseconds: Long = 2000) = CoreConnection(
    baseUrl = url("/").toString().trimEnd('/'),
    address = TEST_ADDRESS,
    client = OkHttpClient.Builder().callTimeout(timeoutMilliseconds, TimeUnit.MILLISECONDS).build(),
)

internal fun jsonResponse(body: String, status: Int = 200): MockResponse =
    MockResponse().setResponseCode(status).setHeader("Content-Type", "application/json").setBody(body)

internal fun errorResponse(code: String, status: Int) = jsonResponse("""{"error":"$code"}""", status)

/** What nginx answers: a status without an error code of the Core. */
internal fun proxyResponse(status: Int): MockResponse =
    MockResponse().setResponseCode(status).setHeader("Content-Type", "text/html").setBody("<html>$status</html>")

internal fun ceremonyResponse(options: String) = jsonResponse(Json.encodeToString(mapOf("ceremony" to "c-1", "options" to options)))

internal fun RecordedRequest.line() = "$method $path"

internal fun RecordedRequest.jsonFields(): Map<String, String> =
    Json.parseToJsonElement(body.readUtf8()).jsonObject.mapValues { it.value.jsonPrimitive.content }

internal class MemorySessionStore(var token: String? = null) : SessionStore {
    override fun read() = token
    override fun write(token: String) {
        this.token = token
    }
    override fun clear() {
        token = null
    }
}

/** A keystore that refuses to store; its error text names the token. */
internal class BrokenSessionStore : SessionStore {
    override fun read(): String? = null
    override fun write(token: String): Unit = throw IllegalStateException("cannot store $token")
    override fun clear() = Unit
}

internal class MemoryAddressStore(var address: CoreAddress? = null) : AddressStore {
    override fun read() = address
    override fun write(address: CoreAddress) {
        this.address = address
    }
}

/** A device that always gives the same answer and remembers the options it got. */
internal class TestDevice(private val answer: PasskeyAnswer) : Passkeys {
    val createOptions = mutableListOf<String>()
    val signInOptions = mutableListOf<String>()

    override suspend fun create(optionsJson: String): PasskeyAnswer = answer.also { createOptions += optionsJson }
    override suspend fun signIn(optionsJson: String): PasskeyAnswer = answer.also { signInOptions += optionsJson }
}

internal fun address(text: String) = checkNotNull(CoreAddress.parse(text))

/** The real database of the App; only the SQLite library is another one than on Android. */
internal fun memoryDatabase(): ItemDatabase = Room.inMemoryDatabaseBuilder<ItemDatabase>().openForTest()

internal fun fileDatabase(file: File): ItemDatabase = Room.databaseBuilder<ItemDatabase>(file.path).openForTest()

private fun RoomDatabase.Builder<ItemDatabase>.openForTest() =
    setDriver(BundledSQLiteDriver()).setQueryCoroutineContext(Dispatchers.IO).build()
