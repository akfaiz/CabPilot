package com.akfaiz.cabpilot.core.data

import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrl
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.channels.ReceiveChannel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.KSerializer
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import com.akfaiz.cabpilot.core.domain.ApiError
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.ControlsInput
import com.akfaiz.cabpilot.core.domain.Credential
import com.akfaiz.cabpilot.core.domain.GameCheckpoints
import com.akfaiz.cabpilot.core.domain.GameStatusReport
import com.akfaiz.cabpilot.core.domain.LanApi
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.NotEnoughSpaceException
import com.akfaiz.cabpilot.core.domain.MapList
import com.akfaiz.cabpilot.core.domain.PairRequest
import com.akfaiz.cabpilot.core.domain.ProtocolException
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.FoundStop
import com.akfaiz.cabpilot.core.domain.AddVia
import com.akfaiz.cabpilot.core.domain.NearbyStops
import com.akfaiz.cabpilot.core.domain.StopList
import com.akfaiz.cabpilot.core.domain.PlaceList
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.PlaceSearch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.ServerInfo
import com.akfaiz.cabpilot.core.domain.SetDestination
import com.akfaiz.cabpilot.core.domain.SetNavigationMode
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.WhereIs
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.core.domain.decodeStreamEvent

/**
 * Client of LAN API v1 for one server. Every connection is pinned to [endpoint].pin inside the TLS
 * handshake; nothing is sent before that check passes.
 */
class LanClient(
    private val endpoint: ServerEndpoint,
    base: OkHttpClient = OkHttpClient(),
) : LanApi {
    private val trust = PinnedTrust(endpoint.pin)

    private val http: OkHttpClient = base.newBuilder()
        .sslSocketFactory(trust.sslSocketFactory, trust.trustManager)
        .hostnameVerifier(trust.hostnameVerifier)
        // Plain HTTP and system-trusted TLS are never used for this server.
        .connectionSpecs(listOf(okhttp3.ConnectionSpec.MODERN_TLS))
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(10, TimeUnit.SECONDS)
        .callTimeout(20, TimeUnit.SECONDS)
        .build()

    override suspend fun serverInfo(): ServerInfo = get("/api/v1/server/info", null, ServerInfo.serializer())

    /** Redeem the QR code's one-use [secret]. Returns after the administrator approved this device. */
    override suspend fun pair(secret: String, deviceName: String): Credential {
        val body = ProtocolJson.encodeToString(PairRequest.serializer(), PairRequest(secret, deviceName))
        // Approval waits for a person (up to 60 s on the server), so allow it.
        return post("/api/v1/pair", null, body, Credential.serializer(), callTimeoutSeconds = 90)
    }

    /** New credential. The old token keeps working until the new one is used once. */
    override suspend fun refresh(token: String): Credential =
        post("/api/v1/session/refresh", token, "", Credential.serializer())

    override suspend fun gameStatus(token: String): GameStatusReport =
        get("/api/v1/game/status", token, GameStatusReport.serializer())

    override suspend fun snapshot(token: String): TelemetrySnapshot =
        get("/api/v1/telemetry/snapshot", token, TelemetrySnapshot.serializer())

    /** The route as it stands now (the stream sends it when it changes). */
    override suspend fun route(token: String): RouteUpdate =
        get("/api/v1/navigation/route", token, RouteUpdate.serializer())

    /** Lead to this world point (meters) instead of the job. The route arrives on the stream. */
    override suspend fun setDestination(token: String, x: Double, z: Double, label: String?) {
        val body = ProtocolJson.encodeToString(SetDestination.serializer(), SetDestination(x, z, label))
        send(Request.Builder().url(endpoint.baseUrl + DESTINATION_PATH).put(body.toRequestBody(JSON)), token)
    }

    override suspend fun setNavigationMode(token: String, mode: NavigationMode) {
        val body = ProtocolJson.encodeToString(SetNavigationMode.serializer(), SetNavigationMode(mode))
        send(Request.Builder().url(endpoint.baseUrl + MODE_PATH).put(body.toRequestBody(JSON)), token)
    }

    override suspend fun searchPlaces(token: String, query: String): List<FoundPlace> {
        val body = ProtocolJson.encodeToString(PlaceSearch.serializer(), PlaceSearch(query))
        return post("/api/v1/navigation/search", token, body, PlaceList.serializer()).places
    }

    override suspend fun leadByCheckpoints(token: String): GameCheckpoints =
        post("/api/v1/navigation/checkpoints", token, "", GameCheckpoints.serializer())

    override suspend fun nearbyStops(token: String, kind: StopKind): List<FoundStop> {
        val body = ProtocolJson.encodeToString(NearbyStops.serializer(), NearbyStops(kind))
        return post("/api/v1/navigation/stops", token, body, StopList.serializer()).stops
    }

    override suspend fun whereIs(token: String, x: Double, z: Double): Whereabouts {
        val body = ProtocolJson.encodeToString(WhereIs.serializer(), WhereIs(x, z))
        return post("/api/v1/navigation/locate", token, body, Whereabouts.serializer())
    }

    override suspend fun wayTo(token: String, x: Double, z: Double): Way {
        val body = ProtocolJson.encodeToString(WhereIs.serializer(), WhereIs(x, z))
        return post("/api/v1/navigation/distance", token, body, Way.serializer())
    }

    /** Forget the chosen point and the stops on the way; the job's destination leads again. */
    override suspend fun clearDestination(token: String) {
        send(Request.Builder().url(endpoint.baseUrl + DESTINATION_PATH).delete(), token)
    }

    override suspend fun addVia(token: String, via: AddVia) {
        val body = ProtocolJson.encodeToString(AddVia.serializer(), via)
        send(Request.Builder().url(endpoint.baseUrl + VIA_PATH).post(body.toRequestBody(JSON)), token)
    }

    override suspend fun removeVia(token: String, id: Long) {
        send(Request.Builder().url("${endpoint.baseUrl}$VIA_PATH/$id").delete(), token)
    }

    override suspend fun maps(token: String): List<AvailableMap> =
        get("/api/v1/maps", token, MapList.serializer()).maps

    private fun mapPath(id: String, resource: String): String = endpoint.baseUrl.toHttpUrl().newBuilder()
        .addPathSegments("api/v1/maps").addPathSegment(id).addPathSegment(resource).build().encodedPath

    /** The manifest of a map; a manifest of another schema version is refused. */
    override suspend fun mapManifest(token: String, id: String): VectorManifest =
        get(mapPath(id, "manifest"), token, VectorManifest.serializer()).also {
            if (it.mapId != id) throw LanException.Protocol("Map id does not match the requested map")
        }

    /**
     * Resume a digest-named partial file. Only a fully verified file is published, so the `.pmtiles` that
     * comes back is never opened before its SHA-256 matched.
     */
    override suspend fun downloadMap(
        token: String,
        manifest: VectorManifest,
        directory: File,
        progress: (Long, Long) -> Unit,
    ): File = downloadMutex.withLock {
        val mapId = manifest.mapId
        val packageSize = manifest.packageSize
        val etag = manifest.etag
        val files = MapFiles(directory, manifest)
        withContext(Dispatchers.IO) {
            files.prepare()
            val check = { coroutineContext.ensureActive() }
            if (files.matches(files.packageFile, check)) {
                progress(packageSize, packageSize)
                return@withContext files.packageFile
            }
            if (files.partialFile.length() >= packageSize) {
                if (files.matches(files.partialFile, check)) return@withContext files.finish(check)
                if (!files.partialFile.delete()) throw IOException("Cannot remove invalid partial map")
            }
            val offset = files.partialFile.length()
            val request = Request.Builder().url(endpoint.baseUrl + mapPath(mapId, "package"))
                .header("Authorization", "Bearer $token")
                .header("Accept-Encoding", "identity")
                .apply {
                    if (offset > 0) {
                        header("Range", "bytes=$offset-")
                        header("If-Range", etag)
                    }
                }.build()
            val call = http.newBuilder().callTimeout(0, TimeUnit.MILLISECONDS)
                .readTimeout(30, TimeUnit.SECONDS).build().newCall(request)
            coroutineScope {
                // Cancel the socket even while a blocking body read is waiting for bytes.
                val watcher = launch(Dispatchers.Default, start = CoroutineStart.UNDISPATCHED) {
                    try { awaitCancellation() } finally { call.cancel() }
                }
                try {
                    val response = try { call.execute() } catch (error: IOException) {
                        check()
                        throw translate(error, null)
                    }
                    response.use {
                        if (!it.isSuccessful) throw translate(IOException("Map download failed"), it)
                        if (it.header("ETag") != etag) throw LanException.Protocol("Map changed; fetch its manifest again")
                        val start = when (it.code) {
                            200 -> 0L
                            206 -> {
                                val expected = "bytes $offset-${packageSize - 1}/${packageSize}"
                                if (offset == 0L || it.header("Content-Range") != expected) {
                                    throw LanException.Protocol("Unexpected map range")
                                }
                                offset
                            }
                            else -> throw LanException.Protocol("Unexpected map response ${it.code}")
                        }
                        val remaining = packageSize - start
                        if (it.body.contentLength() != remaining) throw LanException.Protocol("Unexpected map length")
                        if (directory.usableSpace < remaining) throw NotEnoughSpaceException("Not enough space for this map")
                        progress(start, packageSize)
                        java.io.FileOutputStream(files.partialFile, start > 0).buffered().use { output ->
                            it.body.byteStream().use { input ->
                                val buffer = ByteArray(64 * 1024)
                                var written = start
                                while (true) {
                                    check()
                                    val n = input.read(buffer)
                                    if (n < 0) break
                                    if (n > packageSize - written) throw IOException("Map response exceeds its declared size")
                                    output.write(buffer, 0, n)
                                    written += n
                                    progress(written, packageSize)
                                }
                                if (written != packageSize) throw IOException("Map download ended early")
                            }
                        }
                    }
                    files.finish(check)
                } finally {
                    watcher.cancel()
                }
            }
        }
    }

    /**
     * The live stream. Completes normally when the server closes it (after a [StreamEvent.Bye]
     * when the device was revoked) and fails with a [LanException] otherwise. Cancelling the
     * collector closes the socket.
     */
    override fun stream(token: String, outgoing: ReceiveChannel<ControlsInput>?): Flow<StreamEvent> = callbackFlow<StreamEvent> {
        val request = Request.Builder()
            .url("${endpoint.baseUrl}/api/v1/stream")
            .header("Authorization", "Bearer $token")
            .build()
        val socket = http.newBuilder()
            .callTimeout(0, TimeUnit.MILLISECONDS)
            .pingInterval(10, TimeUnit.SECONDS)
            .build()
            .newWebSocket(request, object : WebSocketListener() {
                override fun onMessage(webSocket: WebSocket, text: String) {
                    val event = try {
                        decodeStreamEvent(text)
                    } catch (error: ProtocolException) {
                        close(LanException.Protocol(error.message ?: "bad stream message", error))
                        webSocket.cancel()
                        return
                    }
                    if (event is StreamEvent.Unknown) return
                    if (trySend(event).isFailure) {
                        // The collector fell far behind. State is idempotent, so reconnecting is the honest fix.
                        close(LanException.Protocol("the app could not keep up with the stream"))
                        webSocket.cancel()
                    }
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    webSocket.close(code, null)
                    close()
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    close()
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    close(translate(t, response))
                }
            })
        val sender = outgoing?.let { inputs ->
            launch { for (input in inputs) socket.send(ProtocolJson.encodeToString(ControlsInput.serializer(), input)) }
        }
        awaitClose {
            sender?.cancel()
            socket.cancel()
        }
    }.buffer(capacity = 256)

    // ---- plumbing ----

    private suspend fun <T> get(path: String, token: String?, serializer: KSerializer<T>): T {
        val request = Request.Builder().url(endpoint.baseUrl + path).apply {
            if (token != null) header("Authorization", "Bearer $token")
        }.build()
        return execute(request, serializer, http)
    }

    /** A request whose answer has no body (204). */
    private suspend fun send(builder: Request.Builder, token: String) {
        val response = http.newCall(builder.header("Authorization", "Bearer $token").build()).await()
        response.use {
            if (!it.isSuccessful) {
                val code = try {
                    ProtocolJson.decodeFromString(ApiError.serializer(), it.body.string()).code
                } catch (_: Exception) {
                    "unknown"
                }
                throw LanException.Api(it.code, code)
            }
        }
    }

    private suspend fun <T> post(
        path: String,
        token: String?,
        json: String,
        serializer: KSerializer<T>,
        callTimeoutSeconds: Long = 20,
    ): T {
        val request = Request.Builder()
            .url(endpoint.baseUrl + path)
            .post(json.toRequestBody(JSON))
            .apply { if (token != null) header("Authorization", "Bearer $token") }
            .build()
        val client = if (callTimeoutSeconds == 20L) http else http.newBuilder().callTimeout(callTimeoutSeconds, TimeUnit.SECONDS).build()
        return execute(request, serializer, client)
    }

    private suspend fun <T> execute(request: Request, serializer: KSerializer<T>, client: OkHttpClient): T {
        val response = client.newCall(request).await()
        response.use {
            val text = try {
                it.body.string()
            } catch (error: IOException) {
                throw translate(error, it)
            }
            if (!it.isSuccessful) {
                val code = try {
                    ProtocolJson.decodeFromString(ApiError.serializer(), text).code
                } catch (_: Exception) {
                    "unknown"
                }
                throw LanException.Api(it.code, code)
            }
            return try {
                ProtocolJson.decodeFromString(serializer, text)
            } catch (error: Exception) {
                throw LanException.Protocol("the PC's answer is not LAN API v1", error)
            }
        }
    }

    private suspend fun Call.await(): Response = suspendCancellableCoroutine { continuation: CancellableContinuation<Response> ->
        continuation.invokeOnCancellation { cancel() }
        enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                continuation.resumeWithException(translate(e, null))
            }

            override fun onResponse(call: Call, response: Response) {
                continuation.resume(response)
            }
        })
    }

    private companion object {
        // A cancelled screen may still be closing its output stream when reopened.
        // Serialize map writes across client instances, not only within one screen.
        val downloadMutex = Mutex()
        val JSON = "application/json".toMediaType()
        const val DESTINATION_PATH = "/api/v1/navigation/destination"
        const val MODE_PATH = "/api/v1/navigation/mode"
        const val VIA_PATH = "/api/v1/navigation/via"

        fun translate(error: Throwable, response: Response?): LanException {
            if (generateSequence(error) { it.cause }.any { it is PinMismatchException }) return LanException.PinMismatch(error)
            if (response != null && !response.isSuccessful) {
                val code = try {
                    ProtocolJson.decodeFromString(ApiError.serializer(), response.peekBody(4096).string()).code
                } catch (_: Exception) {
                    "unknown"
                }
                return LanException.Api(response.code, code)
            }
            return LanException.Unreachable(error)
        }
    }
}
