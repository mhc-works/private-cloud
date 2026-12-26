package mhc.privatecloud.logic

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import mhc.privatecloud.api.apis.DefaultApi
import mhc.privatecloud.api.infrastructure.ClientError
import mhc.privatecloud.api.infrastructure.ClientException
import mhc.privatecloud.api.infrastructure.ServerError
import mhc.privatecloud.api.infrastructure.ServerException
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.RequestBody
import okhttp3.Response
import okio.BufferedSink
import java.io.IOException
import java.io.InterruptedIOException
import java.util.concurrent.TimeUnit

/** Result of a call of the generated API client: every exception to expect is a value here. */
internal sealed interface CoreAnswer<out T> {
    data class Ok<T>(val value: T) : CoreAnswer<T>

    /** `status` is `null` if there was no usable answer; the Core may have handled the request nevertheless. */
    data class Failed(val failure: Failure, val status: Int? = null) : CoreAnswer<Nothing>
}

/** One Core. `address` is its name in failures. This is the only place that knows the exceptions of the generated client. */
class CoreConnection(
    private val baseUrl: String,
    internal val address: String,
    client: OkHttpClient = defaultClient,
) {
    /** The passkeys of a Core are bound to its host. */
    internal val relyingPartyId: String = address.substringBefore(':')

    private val client = client.newBuilder().addInterceptor(::sendBodyOnce).build()

    constructor(address: CoreAddress) : this(address.baseUrl, address.text)

    /** Calls the Core. A `token` goes as bearer with this one call; OkHttp drops it if a redirect leads to another host. */
    internal suspend fun <T> request(token: String? = null, call: (DefaultApi) -> T): CoreAnswer<T> = withContext(Dispatchers.IO) {
        try {
            CoreAnswer.Ok(call(DefaultApi(baseUrl, if (token == null) client else client.withToken(token))))
        } catch (e: ClientException) {
            rejected(e.statusCode, (e.response as? ClientError<*>)?.body)
        } catch (e: ServerException) {
            rejected(e.statusCode, (e.response as? ServerError<*>)?.body)
        } catch (e: InterruptedIOException) { // includes SocketTimeoutException and the timeout of the whole call
            CoreAnswer.Failed(Failure.TimedOut(address))
        } catch (e: IOException) {
            CoreAnswer.Failed(Failure.Unreachable(address))
        } catch (e: RuntimeException) { // the generated client has no common type for an answer outside the contract
            CoreAnswer.Failed(Failure.UnexpectedAnswer(address))
        }
    }

    private fun rejected(status: Int, body: Any?): CoreAnswer.Failed {
        val codeText = errorCodeText(body as? String)
        val failure = when {
            status == HTTP_TOO_MANY_REQUESTS -> Failure.TooManyRequests
            codeText == null -> Failure.HttpError(address, status)
            else -> ErrorCode.decode(codeText)?.let(Failure::Rejected) ?: Failure.UnknownErrorCode(status)
        }
        return CoreAnswer.Failed(failure, status)
    }

    private companion object {
        /** `HttpURLConnection` has no name for it. */
        const val HTTP_TOO_MANY_REQUESTS = 429

        const val CONNECT_TIMEOUT_SECONDS = 5L

        /** The dialog of the device lies between two requests; each request is short. */
        const val CALL_TIMEOUT_SECONDS = 15L

        val defaultClient: OkHttpClient by lazy {
            OkHttpClient.Builder()
                .connectTimeout(CONNECT_TIMEOUT_SECONDS, TimeUnit.SECONDS)
                .callTimeout(CALL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
                .build()
        }

        /**
         * OkHttp repeats a request if a reused connection breaks. A repeated completion would get `unknown_ceremony` for
         * an operation that the Core completed, so a request with a body is never repeated once it was sent.
         */
        fun sendBodyOnce(chain: Interceptor.Chain): Response {
            val request = chain.request()
            val body = request.body ?: return chain.proceed(request)
            val oneShotBody = object : RequestBody() {
                override fun contentType() = body.contentType()
                override fun contentLength() = body.contentLength()
                override fun writeTo(sink: BufferedSink) = body.writeTo(sink)
                override fun isOneShot() = true
            }
            return chain.proceed(request.newBuilder().method(request.method, oneShotBody).build())
        }

        fun OkHttpClient.withToken(token: String): OkHttpClient = newBuilder()
            .addInterceptor { chain -> chain.proceed(chain.request().newBuilder().header("Authorization", "Bearer $token").build()) }
            .build()

        /** The `error` of an error response as text, so that an unknown code stays recognizable; `null` for any other body. */
        fun errorCodeText(body: String?): String? = try {
            ((Json.parseToJsonElement(body.orEmpty()) as? JsonObject)?.get("error") as? JsonPrimitive)?.contentOrNull
        } catch (e: SerializationException) {
            null
        }
    }
}
