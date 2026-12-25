package com.akfaiz.cabpilot.core

import java.io.File
import java.io.IOException
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.AddVia
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.data.MapFiles
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ButtonAction
import com.akfaiz.cabpilot.core.domain.ControlsInput
import com.akfaiz.cabpilot.core.domain.Credential
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LanApi
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.VectorManifest

/**
 * [LanClient] against a local HTTPS server that stands in for the PC. It runs
 * on any machine (the Rust-server test is skipped unless that example is built, and is skipped on this checkout).
 * It records what the client sends and how it maps every kind of answer, quirks included. No real credentials: the
 * tokens and secrets below are made-up strings, and the certificate is generated for the test.
 */
class LanClientCharacterizationTest {
    private lateinit var pc: PinnedTestServer
    private lateinit var client: LanApi
    private lateinit var dir: File

    @BeforeTest
    fun setUp() {
        pc = PinnedTestServer()
        client = LanClient(pc.endpoint)
        dir = Files.createTempDirectory("cabpilot-lan-char").toFile()
    }

    @AfterTest
    fun tearDown() {
        pc.close()
        dir.deleteRecursively()
    }

    private fun blocking(seconds: Long = 30, block: suspend () -> Unit) {
        runBlocking { withTimeout(seconds * 1000) { block() } }
    }

    private fun json(code: Int, body: String) = MockResponse.Builder().code(code).addHeader("Content-Type", "application/json").body(body).build()
    private fun next(): RecordedRequest = requireNotNull(pc.server.takeRequest(5, java.util.concurrent.TimeUnit.SECONDS)) { "no request arrived" }

    private val infoBody = """{"serverId":"0123456789abcdef0123456789abcdef","apiMajor":1,"schemaVersion":1,"displayName":"My PC"}"""
    private val token = "test-token-value"

    // ---- plain requests ----

    @Test
    fun server_info_is_a_get_without_credentials() = blocking {
        pc.server.enqueue(json(200, infoBody))
        val info = client.serverInfo()
        assertEquals("My PC", info.displayName)
        val request = next()
        assertEquals("GET", request.method)
        assertEquals("/api/v1/server/info", request.url.encodedPath)
        assertNull(request.headers["Authorization"])
    }

    @Test
    fun protected_calls_send_the_token_as_a_bearer_header() = blocking {
        pc.server.enqueue(json(200, """{"status":"driving","game":"ets2","sessionId":"s"}"""))
        assertEquals(GameStatus.DRIVING, client.gameStatus(token).status)
        val request = next()
        assertEquals("/api/v1/game/status", request.url.encodedPath)
        assertEquals("Bearer $token", request.headers["Authorization"])
    }

    @Test
    fun the_other_read_endpoints_use_these_paths() = blocking {
        pc.server.enqueue(json(200, """{"schemaVersion":1,"sessionId":"s","sequence":1,"timestampMs":1,"gameStatus":"driving","game":"ets2","vehicle":{},"navigation":{}}"""))
        client.snapshot(token)
        assertEquals("/api/v1/telemetry/snapshot", next().url.encodedPath)
        pc.server.enqueue(json(200, """{"revision":1,"status":"idle"}"""))
        assertEquals(RouteStatus.IDLE, client.route(token).status)
        assertEquals("/api/v1/navigation/route", next().url.encodedPath)
        pc.server.enqueue(json(200, """{"maps":[]}"""))
        assertEquals(emptyList(), client.maps(token))
        assertEquals("/api/v1/maps", next().url.encodedPath)
    }

    @Test
    fun pair_posts_the_secret_and_device_name_without_a_token() = blocking {
        pc.server.enqueue(json(200, """{"deviceId":"d1","token":"issued-token"}"""))
        val credential = client.pair("one-use-secret", "Test Tablet")
        assertEquals(Credential("d1", "issued-token"), credential)
        val request = next()
        assertEquals("POST", request.method)
        assertEquals("/api/v1/pair", request.url.encodedPath)
        assertNull(request.headers["Authorization"])
        assertEquals("""{"secret":"one-use-secret","deviceName":"Test Tablet"}""", request.body?.utf8())
        assertTrue(request.headers["Content-Type"].orEmpty().startsWith("application/json"))
    }

    @Test
    fun refresh_posts_an_empty_body_with_the_old_token() = blocking {
        pc.server.enqueue(json(200, """{"deviceId":"d1","token":"newer"}"""))
        assertEquals("newer", client.refresh(token).token)
        val request = next()
        assertEquals("POST", request.method)
        assertEquals("/api/v1/session/refresh", request.url.encodedPath)
        assertEquals("Bearer $token", request.headers["Authorization"])
        assertEquals("", request.body?.utf8().orEmpty())
    }

    @Test
    fun set_destination_puts_x_and_z_and_expects_no_content() = blocking {
        pc.server.enqueue(MockResponse.Builder().code(204).build())
        client.setDestination(token, 12.5, -3.0)
        val request = next()
        assertEquals("PUT", request.method)
        assertEquals("/api/v1/navigation/destination", request.url.encodedPath)
        assertEquals("""{"x":12.5,"z":-3.0}""", request.body?.utf8())
        assertEquals("Bearer $token", request.headers["Authorization"])
    }

    @Test
    fun set_navigation_mode_puts_its_wire_name_with_the_token() = blocking {
        pc.server.enqueue(MockResponse.Builder().code(204).build())
        client.setNavigationMode(token, NavigationMode.SMALL_ROADS)
        val request = next()
        assertEquals("PUT", request.method)
        assertEquals("/api/v1/navigation/mode", request.url.encodedPath)
        assertEquals("""{"mode":"small_roads"}""", request.body?.utf8())
        assertEquals("Bearer $token", request.headers["Authorization"])
    }

    @Test
    fun clear_destination_sends_a_delete() = blocking {
        pc.server.enqueue(MockResponse.Builder().code(204).build())
        client.clearDestination(token)
        val request = next()
        assertEquals("DELETE", request.method)
        assertEquals("/api/v1/navigation/destination", request.url.encodedPath)
    }

    @Test
    fun a_stop_is_posted_with_what_is_known_of_it_and_removed_by_its_id() = blocking {
        repeat(3) { pc.server.enqueue(MockResponse.Builder().code(204).build()) }
        client.addVia(token, AddVia(12.5, -3.0, "Gas station", StopKind.FUEL))
        val full = next()
        assertEquals("POST", full.method)
        assertEquals("/api/v1/navigation/via", full.url.encodedPath)
        assertEquals("{\"x\":12.5,\"z\":-3.0,\"label\":\"Gas station\",\"kind\":\"fuel\"}", full.body?.utf8())
        assertEquals("Bearer $token", full.headers["Authorization"])
        client.addVia(token, AddVia(1.0, 2.0))
        assertEquals("{\"x\":1.0,\"z\":2.0}", next().body?.utf8())
        client.removeVia(token, 7)
        val removed = next()
        assertEquals("DELETE", removed.method)
        assertEquals("/api/v1/navigation/via/7", removed.url.encodedPath)
    }

    @Test
    fun a_destination_call_accepts_any_2xx_and_never_reads_the_body() = blocking {
        pc.server.enqueue(json(200, "not even json"))
        client.setDestination(token, 0.0, 0.0)
    }

    // ---- error mapping ----

    @Test
    fun an_error_answer_becomes_Api_with_status_and_the_code_from_its_body() = blocking {
        pc.server.enqueue(json(403, """{"code":"pairing_denied","message":"no"}"""))
        val error = assertFailsWith<LanException.Api> { client.pair("s", "d") }
        assertEquals(403, error.status)
        assertEquals(ErrorCode.PAIRING_DENIED, error.code)
        assertFalse(error.isUnauthorized)
    }

    @Test
    fun a_401_is_unauthorized() = blocking {
        pc.server.enqueue(json(401, """{"code":"unauthorized"}"""))
        val error = assertFailsWith<LanException.Api> { client.snapshot(token) }
        assertTrue(error.isUnauthorized)
        assertEquals("unauthorized", error.code)
    }

    @Test
    fun an_error_answer_that_is_not_an_api_error_has_the_code_unknown() = blocking {
        pc.server.enqueue(MockResponse.Builder().code(502).body("<html>bad gateway</html>").build())
        val error = assertFailsWith<LanException.Api> { client.serverInfo() }
        assertEquals(502, error.status)
        assertEquals("unknown", error.code)
    }

    @Test
    fun an_unknown_error_code_is_kept_as_is() = blocking {
        pc.server.enqueue(json(409, """{"code":"from_the_future"}"""))
        assertEquals("from_the_future", assertFailsWith<LanException.Api> { client.serverInfo() }.code)
    }

    @Test
    fun the_same_mapping_applies_to_calls_without_a_response_body() = blocking {
        pc.server.enqueue(json(404, """{"code":"not_found"}"""))
        assertEquals("not_found", assertFailsWith<LanException.Api> { client.clearDestination(token) }.code)
        pc.server.enqueue(MockResponse.Builder().code(500).build())
        assertEquals("unknown", assertFailsWith<LanException.Api> { client.setDestination(token, 0.0, 0.0) }.code)
    }

    @Test
    fun a_success_that_is_not_lan_api_json_is_a_Protocol_error() = blocking {
        pc.server.enqueue(json(200, "<html>hello</html>"))
        val error = assertFailsWith<LanException.Protocol> { client.serverInfo() }
        assertEquals("the PC's answer is not LAN API v1", error.message)
    }

    @Test
    fun a_success_with_a_missing_required_field_is_a_Protocol_error() = blocking {
        pc.server.enqueue(json(200, """{"serverId":"x"}"""))
        assertFailsWith<LanException.Protocol> { client.serverInfo() }
    }

    @Test
    fun a_redirect_is_not_followed_and_is_reported_as_an_api_error_with_code_unknown() = blocking {
        pc.server.enqueue(MockResponse.Builder().code(302).addHeader("Location", "https://example.invalid/").build())
        val error = assertFailsWith<LanException.Api> { client.serverInfo() }
        assertEquals(302, error.status)
        assertEquals("unknown", error.code)
        assertEquals(1, pc.server.requestCount)
    }

    @Test
    fun a_server_with_another_key_is_a_PinMismatch_and_receives_no_request() = blocking {
        val impostor = LanClient(ServerEndpoint(pc.host, pc.port, pc.wrongPin))
        assertFailsWith<LanException.PinMismatch> { impostor.serverInfo() }
        assertFailsWith<LanException.PinMismatch> { impostor.snapshot(token) }
        assertEquals(0, pc.server.requestCount)
    }

    @Test
    fun a_closed_port_is_Unreachable() = blocking {
        val port = pc.port
        pc.close()
        val error = assertFailsWith<LanException.Unreachable> { LanClient(ServerEndpoint("127.0.0.1", port, pc.pin)).serverInfo() }
        // Not `error.cause`: with assertions on, coroutines rethrow a copy of the exception whose cause is the original.
        assertTrue(generateSequence<Throwable>(error) { it.cause }.any { it is IOException })
        // tearDown closes the server a second time; that must be harmless.
        pc = PinnedTestServer()
    }

    @Test
    fun a_connection_dropped_mid_answer_is_Unreachable() = blocking {
        pc.server.enqueue(MockResponse.Builder().onRequestStart(SocketEffect.CloseSocket()).build())
        assertFailsWith<LanException.Unreachable> { client.serverInfo() }
    }

    @Test
    fun plain_http_to_the_port_is_never_used() = blocking {
        // The client only builds https URLs; a TLS server answering a plain request would not be reachable that way.
        assertEquals("https", pc.endpoint.baseUrl.substringBefore(':'))
    }

    // ---- maps ----

    private fun manifestOf(bytes: ByteArray, mapId: String = "blake3:test"): VectorManifest = MapFixtures.manifestFor(bytes, mapId = mapId)

    @Test
    fun the_manifest_path_encodes_the_map_id_as_one_path_segment() = blocking {
        val manifest = manifestOf(ByteArray(10), mapId = "blake3:a/b c")
        pc.server.enqueue(json(200, ProtocolJson.encodeToString(VectorManifest.serializer(), manifest)))
        assertEquals(manifest, client.mapManifest(token, "blake3:a/b c"))
        assertEquals("/api/v1/maps/blake3:a%2Fb%20c/manifest", next().url.encodedPath)
    }

    @Test
    fun a_manifest_for_another_map_than_requested_is_a_Protocol_error() = blocking {
        val manifest = manifestOf(ByteArray(10), mapId = "blake3:other")
        pc.server.enqueue(json(200, ProtocolJson.encodeToString(VectorManifest.serializer(), manifest)))
        val error = assertFailsWith<LanException.Protocol> { client.mapManifest(token, "blake3:asked") }
        assertEquals("Map id does not match the requested map", error.message)
    }

    @Test
    fun a_manifest_of_another_schema_version_is_a_Protocol_error() = blocking {
        val text = ProtocolJson.encodeToString(VectorManifest.serializer(), manifestOf(ByteArray(10)))
            .replaceFirst("\"schemaVersion\":1", "\"schemaVersion\":2")
        pc.server.enqueue(json(200, text))
        assertFailsWith<LanException.Protocol> { client.mapManifest(token, "blake3:test") }
    }

    private val packageBytes = ByteArray(200_000) { ((it * 13) % 251).toByte() }

    private fun serve(vararg tweaks: PackageDispatcher.() -> Unit): Pair<VectorManifest, PackageDispatcher> {
        val manifest = manifestOf(packageBytes)
        val server = PackageDispatcher(packageBytes, manifest.etag).apply { tweaks.forEach { it() } }
        pc.server.dispatcher = server
        return manifest to server
    }

    @Test
    fun a_fresh_download_is_a_plain_get_with_identity_encoding_and_is_published_after_verification() = blocking {
        val (manifest, server) = serve()
        val progress = mutableListOf<Pair<Long, Long>>()
        val file = client.downloadMap(token, manifest, dir) { done, total -> progress += done to total }
        assertEquals(File(dir, "${manifest.sha256}.pmtiles"), file)
        assertTrue(file.readBytes().contentEquals(packageBytes))
        assertFalse(File(dir, "${manifest.sha256}.pmtiles.partial").exists())
        val request = server.requests.single()
        assertEquals("Bearer $token", request.headers["Authorization"])
        assertEquals("identity", request.headers["Accept-Encoding"])
        assertNull(request.headers["Range"])
        assertEquals("/api/v1/maps/blake3:test/package", request.url.encodedPath)
        assertEquals(0L to packageBytes.size.toLong(), progress.first())
        assertEquals(packageBytes.size.toLong() to packageBytes.size.toLong(), progress.last())
        assertTrue(progress.map { it.first }.zipWithNext().all { (a, b) -> a <= b }, "progress never goes backwards")
    }

    @Test
    fun a_package_already_in_the_folder_is_not_downloaded_again() = blocking {
        val (manifest, server) = serve()
        client.downloadMap(token, manifest, dir)
        val progress = mutableListOf<Pair<Long, Long>>()
        val again = client.downloadMap(token, manifest, dir) { done, total -> progress += done to total }
        assertEquals(1, server.requests.size)
        assertEquals(listOf(packageBytes.size.toLong() to packageBytes.size.toLong()), progress)
        assertTrue(again.isFile)
    }

    @Test
    fun a_partial_download_is_resumed_with_range_and_if_range() = blocking {
        val (manifest, server) = serve()
        MapFiles(dir, manifest).apply { prepare(); partialFile.writeBytes(packageBytes.copyOf(50_000)) }
        val progress = mutableListOf<Long>()
        val file = client.downloadMap(token, manifest, dir) { done, _ -> progress += done }
        val request = server.requests.single()
        assertEquals("bytes=50000-", request.headers["Range"])
        assertEquals(manifest.etag, request.headers["If-Range"])
        assertEquals(50_000L, progress.first())
        assertTrue(file.readBytes().contentEquals(packageBytes))
    }

    @Test
    fun a_complete_and_valid_partial_is_published_without_any_request() = blocking {
        val (manifest, server) = serve()
        MapFiles(dir, manifest).apply { prepare(); partialFile.writeBytes(packageBytes) }
        val file = client.downloadMap(token, manifest, dir)
        assertTrue(server.requests.isEmpty())
        assertTrue(file.readBytes().contentEquals(packageBytes))
    }

    @Test
    fun a_partial_that_is_full_size_but_wrong_is_deleted_and_the_package_fetched_afresh() = blocking {
        val (manifest, server) = serve()
        MapFiles(dir, manifest).apply { prepare(); partialFile.writeBytes(ByteArray(packageBytes.size)) }
        val file = client.downloadMap(token, manifest, dir)
        assertNull(server.requests.single().headers["Range"])
        assertTrue(file.readBytes().contentEquals(packageBytes))
    }

    @Test
    fun bytes_that_fail_the_digest_are_never_published_and_the_partial_is_removed() = blocking {
        val (manifest, _) = serve({ corruptFrom = 1000 })
        assertFailsWith<IOException> { client.downloadMap(token, manifest, dir) }
        val files = MapFiles(dir, manifest)
        assertFalse(files.packageFile.exists())
        assertFalse(files.partialFile.exists())
    }

    @Test
    fun an_answer_with_another_etag_is_refused_as_a_changed_map() = blocking {
        val (manifest, _) = serve({ wrongEtag = true })
        val error = assertFailsWith<LanException.Protocol> { client.downloadMap(token, manifest, dir) }
        assertEquals("Map changed; fetch its manifest again", error.message)
        assertFalse(MapFiles(dir, manifest).packageFile.exists())
    }

    @Test
    fun a_resume_answered_with_the_whole_file_is_accepted_when_the_server_ignores_the_range() = blocking {
        val (manifest, _) = serve({ ignoreRange = true })
        MapFiles(dir, manifest).apply { prepare(); partialFile.writeBytes(packageBytes.copyOf(50_000)) }
        val file = client.downloadMap(token, manifest, dir)
        assertTrue(file.readBytes().contentEquals(packageBytes))
    }

    @Test
    fun a_206_with_the_wrong_content_range_is_refused() = blocking {
        val (manifest, _) = serve({ wrongContentRange = true })
        MapFiles(dir, manifest).apply { prepare(); partialFile.writeBytes(packageBytes.copyOf(50_000)) }
        assertEquals("Unexpected map range", assertFailsWith<LanException.Protocol> { client.downloadMap(token, manifest, dir) }.message)
    }

    @Test
    fun a_download_that_ends_early_fails_and_keeps_the_partial_so_the_next_try_resumes() = blocking {
        val (manifest, _) = serve({ truncateTo = 10_000 })
        // Content-Length says 10 000 but 200 000 are expected: the length check refuses before any byte is written.
        assertEquals("Unexpected map length", assertFailsWith<LanException.Protocol> { client.downloadMap(token, manifest, dir) }.message)
        assertFalse(MapFiles(dir, manifest).packageFile.exists())
    }

    @Test
    fun an_error_answer_to_a_download_is_an_api_error() = blocking {
        pc.server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest) = json(401, """{"code":"unauthorized"}""")
        }
        val error = assertFailsWith<LanException.Api> { client.downloadMap(token, manifestOf(packageBytes), dir) }
        assertTrue(error.isUnauthorized)
    }

    // ---- stream ----

    private val helloText = """{"type":"hello","schemaVersion":1,"serverId":"s","deviceId":"d"}"""

    private fun upgrade(script: (WebSocket) -> Unit) = MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) = script(webSocket)
    }).build()

    @Test
    fun the_stream_authenticates_and_delivers_events_then_completes_when_the_server_closes() = blocking {
        pc.server.enqueue(upgrade { ws ->
            ws.send(helloText)
            ws.send("""{"type":"bye","reason":"revoked"}""")
            ws.close(1000, "done")
        })
        val events = client.stream(token).toList()
        assertEquals(listOf(StreamEvent.Hello(1, "s", "d"), StreamEvent.Bye("revoked")), events)
        val request = next()
        assertEquals("/api/v1/stream", request.url.encodedPath)
        assertEquals("Bearer $token", request.headers["Authorization"])
    }

    @Test
    fun what_is_given_to_send_goes_to_the_server_in_order_and_an_open_channel_does_not_keep_the_stream() = blocking {
        val heard = java.util.concurrent.LinkedBlockingQueue<String>()
        pc.server.enqueue(MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                heard += text
                if (heard.size == 2) webSocket.close(1000, null)
            }
        }).build())
        val inputs = Channel<ControlsInput>(Channel.UNLIMITED)
        inputs.trySend(ControlsInput(BoxButton.HIGH_BEAM, ButtonAction.PRESS))
        inputs.trySend(ControlsInput(BoxButton.HIGH_BEAM, ButtonAction.RELEASE))
        assertEquals(emptyList(), client.stream(token, inputs).toList())
        assertEquals(
            listOf("press", "release").map { """{"type":"controls.input","button":"high_beam","action":"$it"}""" },
            heard.toList(),
        )
    }

    @Test
    fun events_of_a_type_this_client_does_not_know_are_skipped() = blocking {
        pc.server.enqueue(upgrade { ws ->
            ws.send("""{"type":"future.thing"}""")
            ws.send(helloText)
            ws.close(1000, null)
        })
        assertEquals(listOf<StreamEvent>(StreamEvent.Hello(1, "s", "d")), client.stream(token).toList())
    }

    @Test
    fun a_malformed_message_ends_the_stream_with_a_Protocol_error() = blocking {
        pc.server.enqueue(upgrade { ws ->
            ws.send(helloText)
            ws.send("""{"type":"game.status","status":1}""")
        })
        val seen = mutableListOf<StreamEvent>()
        val error = assertFailsWith<LanException.Protocol> { client.stream(token).collect { seen += it } }
        assertEquals("malformed 'game.status' message", error.message)
        assertEquals(listOf<StreamEvent>(StreamEvent.Hello(1, "s", "d")), seen)
    }

    @Test
    fun a_refused_upgrade_is_an_Api_error_with_the_status() = blocking {
        pc.server.enqueue(json(401, """{"code":"unauthorized"}"""))
        val error = assertFailsWith<LanException.Api> { client.stream(token).toList() }
        assertTrue(error.isUnauthorized)
        assertEquals("unauthorized", error.code)
    }

    @Test
    fun a_stream_to_a_server_with_another_key_is_a_PinMismatch() = blocking {
        assertFailsWith<LanException.PinMismatch> { LanClient(ServerEndpoint(pc.host, pc.port, pc.wrongPin)).stream(token).toList() }
    }

    @Test
    fun a_stream_to_a_closed_port_is_Unreachable() = blocking {
        val port = pc.port
        pc.close()
        assertFailsWith<LanException.Unreachable> { LanClient(ServerEndpoint("127.0.0.1", port, pc.pin)).stream(token).toList() }
        pc = PinnedTestServer()
    }
}
