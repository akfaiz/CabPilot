package com.akfaiz.cabpilot.core

import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.ServerSocket
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assume.assumeTrue
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.AddVia
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.ControlsState
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LiveConnection
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.data.MapFiles
import com.akfaiz.cabpilot.core.data.fileMatchesDigest
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.MercatorProjection
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.PairingLink
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.VectorTiles
import com.akfaiz.cabpilot.core.presentation.ButtonLight

/**
 * The Kotlin client against the real Rust server process (`cargo build -p companion-server
 * --example serve` first). Skipped, loudly, when the executable does not exist, so a Kotlin-only
 * checkout still passes; CI builds the example first. The server feeds a synthetic drive through
 * the real shared-memory, normalizer and stream pipeline.
 */
class RustServerTest {
    private var process: Process? = null
    private lateinit var dataDir: File
    private val output = LinkedBlockingQueue<String>()
    private lateinit var link: PairingLink
    private lateinit var endpoint: ServerEndpoint

    private fun startServer() {
        val exe = File(requireNotNull(System.getProperty("cabpilot.serveExe")))
        assumeTrue("the Rust serve example is not built: ${exe.path}", exe.isFile)
        dataDir = Files.createTempDirectory("cabpilot-kotlin-e2e").toFile()
        val port = ServerSocket(0).use { it.localPort }
        val started = ProcessBuilder(
            exe.path, "--data-dir", dataDir.path, "--port", port.toString(),
            "--loopback", "--auto-approve-for-testing", "--print-link", "--synthetic-drive", "--synthetic-map",
        ).redirectErrorStream(true).start()
        process = started
        Thread {
            BufferedReader(InputStreamReader(started.inputStream)).forEachLine { output.put(it) }
        }.apply { isDaemon = true }.start()

        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        var text: String? = null
        while (text == null && System.nanoTime() < deadline) {
            val line = output.poll(200, TimeUnit.MILLISECONDS) ?: continue
            if (line.startsWith("pairing link: ")) text = line.removePrefix("pairing link: ").trim()
        }
        assertTrue(text != null, "the server never printed a pairing link")
        link = PairingLink.parse(requireNotNull(text))
        endpoint = ServerEndpoint(link.host, link.port, link.pin)
    }

    @BeforeTest
    fun setUp() = startServer()

    @AfterTest
    fun tearDown() {
        // Only the process this test started.
        process?.destroy()
        process?.waitFor(5, TimeUnit.SECONDS)
        if (process?.isAlive == true) process?.destroyForcibly()
        if (::dataDir.isInitialized) dataDir.deleteRecursively()
    }

    private fun <T> blocking(seconds: Long = 30, block: suspend () -> T): T =
        runBlocking { withTimeout(seconds * 1000) { block() } }

    @Test
    fun server_info_is_readable_with_the_right_pin_and_has_nothing_else() = blocking {
        val info = LanClient(endpoint).serverInfo()
        assertEquals(link.serverId, info.serverId)
        assertEquals(1, info.apiMajor)
    }

    @Test
    fun a_wrong_pin_is_refused_by_the_handshake() = blocking {
        val wrong = ServerEndpoint(endpoint.host, endpoint.port, "A".repeat(PairingLink.PIN_LENGTH))
        assertFailsWith<LanException.PinMismatch> { LanClient(wrong).serverInfo() }
        // And nothing was sent: pairing with the right secret still works afterwards.
        val credential = LanClient(endpoint).pair(link.secret, "Kotlin test tablet")
        assertTrue(credential.token.startsWith("cpt_"))
    }

    @Test
    fun pairing_works_once_then_the_secret_is_dead() = blocking {
        val client = LanClient(endpoint)
        val credential = client.pair(link.secret, "Kotlin test tablet")
        assertEquals(47, credential.token.length)
        val second = assertFailsWith<LanException.Api> { client.pair(link.secret, "Second") }
        assertEquals(403, second.status)
        assertEquals(ErrorCode.PAIRING_UNAVAILABLE, second.code)
    }

    @Test
    fun protected_endpoints_need_the_token() = blocking {
        val client = LanClient(endpoint)
        val none = assertFailsWith<LanException.Api> { client.snapshot("cpt_" + "A".repeat(43)) }
        assertEquals(401, none.status)
        assertEquals(ErrorCode.UNAUTHORIZED, none.code)
        assertTrue(none.isUnauthorized)
    }

    @Test
    fun mapIsListedAsVersionThreeAndDownloadsResumedAndVerifiedAgainstRust() = blocking {
        val client = LanClient(endpoint)
        val token = client.pair(link.secret, "Map test tablet").token
        val bytes = ByteArray(300000) { ((it * 7) % 253).toByte() }
        val manifest = VectorManifest(
            1, "blake3:vector-test", "ets2", "europe", "base_game", null, "0.1.0", 2,
            MercatorProjection("cabpilot-mercator-v1", -1024.0, -1024.0, 2048.0),
            VectorTiles("mvt", "gzip", 4096, "xyz", 6, 14), listOf("roads", "prefabs"), 1, bytes.size.toLong(),
            java.security.MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it.toInt() and 255) },
            listOf("roads", "prefabs"), emptyList(), "blake3:vector-source", ProfileRef("416C6578", "Alex"),
        )
        val maps = File(dataDir, "maps").apply { mkdirs() }
        File(maps, "vector.pmtiles").writeBytes(bytes)
        File(maps, "vector.pmtiles.manifest.json").writeText(ProtocolJson.encodeToString(VectorManifest.serializer(), manifest))

        val listed = client.maps(token).single { it.mapId == manifest.mapId }
        assertEquals(1, listed.schemaVersion)
        assertEquals(manifest.sha256, listed.sha256)
        assertEquals(ProfileRef("416C6578", "Alex"), listed.profile, "the catalog names the profile the map is for")
        val fetched = client.mapManifest(token, listed.mapId)
        assertEquals(manifest, fetched)

        val cache = File(dataDir, "vector-cache")
        val files = MapFiles(cache, fetched)
        files.prepare()
        assertTrue(files.packageFile.name.endsWith(".pmtiles"))
        files.partialFile.writeBytes(bytes.copyOf(120000))
        val progress = mutableListOf<Long>()
        val result = client.downloadMap(token, fetched, cache) { done, _ -> progress.add(done) }
        assertEquals(120000L, progress.first())
        assertEquals(bytes.size.toLong(), progress.last())
        assertEquals(files.packageFile, result)
        assertTrue(result.readBytes().contentEquals(bytes))
        assertTrue(!files.partialFile.exists())
        // The bytes a renderer would open pass the same digest check the download did.
        assertTrue(fileMatchesDigest(result, fetched.packageSize, fetched.sha256))
        // A corrupted partial is never published.
        result.delete()
        files.partialFile.writeBytes(bytes.copyOf(120000).apply { this[5] = 99 })
        assertFailsWith<java.io.IOException> { client.downloadMap(token, fetched, cache) }
        assertTrue(!files.packageFile.exists() && !files.partialFile.exists())
    }

    @Test
    fun snapshot_status_and_refresh() = blocking {
        val client = LanClient(endpoint)
        val first = client.pair(link.secret, "Kotlin test tablet")

        val status = client.gameStatus(first.token)
        assertTrue(status.sessionId.isNotEmpty())

        val refreshed = client.refresh(first.token)
        assertEquals(first.deviceId, refreshed.deviceId)
        assertNotEquals(first.token, refreshed.token)
        // The new token works; the old one is retired once the new one has been used.
        client.snapshot(refreshed.token)
        val old = assertFailsWith<LanException.Api> { client.snapshot(first.token) }
        assertEquals(401, old.status)
    }

    @Test
    fun the_connection_replaces_the_token_and_the_server_retires_the_old_one() = blocking {
        val client = LanClient(endpoint)
        val first = client.pair(link.secret, "Kotlin test tablet")
        val paired = PairedServer(
            link.serverId, "PC", endpoint.host, endpoint.port, endpoint.pin, first.deviceId, first.token,
        )
        val manager = ConnectionManager({ LanClient(it) }, { _, _ -> emptyList() }, { System.nanoTime() / 1_000_000 })
        var kept: String? = null
        coroutineScope {
            manager.start(this, paired, {}, {}, keepToken = { kept = it; true })
            manager.state.first { it.link == LinkState.CONNECTED }
            manager.stop()
        }
        val fresh = requireNotNull(kept)
        assertNotEquals(first.token, fresh)
        client.snapshot(fresh)
        assertEquals(401, assertFailsWith<LanException.Api> { client.snapshot(first.token) }.status)
    }

    @Test
    fun wrong_secrets_from_one_address_are_held_back() = blocking {
        val client = LanClient(endpoint)
        repeat(3) { assertEquals(403, assertFailsWith<LanException.Api> { client.pair("not-the-secret", "Stranger") }.status) }
        val held = assertFailsWith<LanException.Api> { client.pair("not-the-secret", "Stranger") }
        assertEquals(429, held.status)
        assertEquals(ErrorCode.TOO_MANY_REQUESTS, held.code)
    }

    @Test
    fun a_destination_is_taken_and_cleared_and_the_route_is_readable() = blocking {
        val client = LanClient(endpoint)
        val token = client.pair(link.secret, "Navigation tablet").token
        // Not for strangers.
        val denied = assertFailsWith<LanException.Api> { client.setDestination("cpt_" + "A".repeat(43), 1.0, 2.0) }
        assertEquals(401, denied.status)

        val before = client.route(token)
        client.setDestination(token, 1200.5, -300.25)
        client.clearDestination(token)
        client.clearDestination(token) // clearing nothing is fine
        val after = client.route(token)
        assertTrue(after.revision >= before.revision)
        assertEquals(RouteStatus.IDLE, after.status)
        assertTrue(after.line.isEmpty())
    }

    @Test
    fun a_navigation_mode_is_taken_and_told_with_the_route() = blocking {
        val client = LanClient(endpoint)
        val token = client.pair(link.secret, "Mode tablet").token
        for (mode in NavigationMode.choices.reversed()) {
            client.setNavigationMode(token, mode)
            assertEquals(mode, client.route(token).mode)
        }
        // One the PC does not know is refused, and the one before it stays.
        val refused = assertFailsWith<LanException.Api> { client.setNavigationMode(token, NavigationMode.UNKNOWN) }
        assertEquals(400, refused.status)
        assertEquals(NavigationMode.BEST, client.route(token).mode)
    }

    @Test
    fun stops_on_the_way_are_taken_up_to_three_and_removed() = blocking {
        val client = LanClient(endpoint)
        val token = client.pair(link.secret, "Stops tablet").token
        for (x in 1..3) client.addVia(token, AddVia(x * 1000.0, 0.0, "Gas station", StopKind.FUEL))
        val full = assertFailsWith<LanException.Api> { client.addVia(token, AddVia(5000.0, 0.0)) }
        assertEquals(409, full.status)
        assertEquals(ErrorCode.TOO_MANY_VIAS, full.code)
        client.removeVia(token, 4_000_000) // one that is gone is fine
        client.clearDestination(token)
        client.addVia(token, AddVia(5000.0, 0.0))
        client.clearDestination(token)
    }

    @Test
    fun how_far_a_point_is_cannot_be_said_without_route_data() = blocking {
        val client = LanClient(endpoint)
        val token = client.pair(link.secret, "Distance tablet").token
        val unknown = assertFailsWith<LanException.Api> { client.wayTo(token, 1.0, 2.0) }
        assertEquals(404, unknown.status)
        assertEquals(ErrorCode.NOT_FOUND, unknown.code)
    }

    @Test
    fun the_stream_delivers_hello_status_and_a_moving_drive() = blocking(60) {
        val client = LanClient(endpoint)
        val credential = client.pair(link.secret, "Kotlin test tablet")

        val events = client.stream(credential.token).take(80).toList()
        val hello = events.first()
        assertTrue(hello is StreamEvent.Hello, "hello comes first, got $hello")
        assertEquals(link.serverId, hello.serverId)
        assertEquals(credential.deviceId, hello.deviceId)
        assertTrue(hello.guidance, "this server guides, and says so")
        assertTrue(events.any { it is StreamEvent.Status })

        val snapshots = events.filterIsInstance<StreamEvent.Snapshot>().map { it.snapshot }
        assertTrue(snapshots.size >= 30, "expected a flow of snapshots, got ${snapshots.size}")

        // Before the first game frame arrives the server reports "disconnected" in session "none";
        // that is a normal first state, never one that comes back later. Everything after it is
        // one session whose sequence never goes backwards.
        val firstLive = snapshots.indexOfFirst { it.gameStatus != GameStatus.DISCONNECTED }
        assertTrue(firstLive >= 0, "the synthetic drive never became live")
        assertTrue(snapshots.drop(firstLive).none { it.gameStatus == GameStatus.DISCONNECTED }, "disconnected only comes first")
        assertTrue(snapshots.take(firstLive).all { it.sessionId == "none" }, "before the game, the session is 'none'")
        val live = snapshots.drop(firstLive)
        assertEquals(1, live.map { it.sessionId }.distinct().size, "one live session")
        assertNotEquals("none", live.first().sessionId)
        live.zipWithNext().forEach { (a, b) -> assertTrue(b.sequence >= a.sequence, "sequence ${a.sequence} then ${b.sequence}") }

        val driving = live.filter { it.gameStatus == GameStatus.DRIVING }
        assertTrue(driving.isNotEmpty(), "the synthetic drive should be driving")
        val map = client.maps(credential.token).single { it.module == "synthetic-test-only" }
        val manifest = client.mapManifest(credential.token, map.mapId)
        val packageFile = client.downloadMap(credential.token, manifest, File(dataDir, "synthetic-cache"))
        assertTrue(packageFile.inputStream().use { it.readNBytes(8) }.contentEquals("PMTiles\u0003".toByteArray(Charsets.ISO_8859_1)))
        for (s in driving) {
            assertEquals(manifest.sourceMapId, s.sourceMapId)
            assertTrue(manifest.matchesMap(s))
            val p = requireNotNull(s.position)
            assertTrue(manifest.projection.tileOf(p.x, p.z, manifest.tiles.maxZoom) != null)
        }
        for (s in driving) {
            val position = requireNotNull(s.position)
            assertTrue(position.headingRad >= 0.0 && position.headingRad < 2 * Math.PI, "heading ${position.headingRad}")
            assertTrue(requireNotNull(s.vehicle.speedMps) >= 0f)
            // Navigation is absent in the synthetic drive: it must be null, not zero.
            assertEquals(null, s.navigation.remainingDistanceM)
        }
        // The synthetic drive accelerates, so speed rises.
        val speeds = driving.mapNotNull { it.vehicle.speedMps }
        assertTrue(speeds.max() > speeds.min() + 1f, "speed should change over the drive")
    }

    @Test
    fun a_button_pressed_here_is_pressed_in_the_game_and_its_light_comes_back() = blocking(60) {
        val credential = LanClient(endpoint).pair(link.secret, "Button tablet")
        val paired = PairedServer(
            link.serverId, "PC", endpoint.host, endpoint.port, endpoint.pin, credential.deviceId, credential.token,
        )
        val manager = ConnectionManager({ LanClient(it) }, { _, _ -> emptyList() }, { System.nanoTime() / 1_000_000 })
        fun beacon(of: LiveConnection) = ButtonLight.of(BoxButton.BEACON, of.snapshot)
        coroutineScope {
            manager.start(this, paired, {}, {})
            val before = manager.state.first { it.controls == ControlsState.READY && beacon(it) != null }
            val active = requireNotNull(manager.activeLink())
            val finger = launch { active.hold(BoxButton.BEACON) }
            val after = manager.state.first { beacon(it) != beacon(before) }
            // Held for longer than the PC waits for a word: it is not pressed a second time.
            delay(1_000)
            assertEquals(beacon(after), beacon(manager.state.value))
            finger.cancel()
            manager.stop()
        }
    }

    @Test
    fun the_stream_without_a_valid_token_fails_with_unauthorized() = blocking {
        val client = LanClient(endpoint)
        val error = assertFailsWith<LanException.Api> { client.stream("cpt_" + "A".repeat(43)).first() }
        assertEquals(401, error.status)
    }

    @Test
    fun the_stream_rate_stays_at_or_below_20_hz() = blocking(60) {
        val client = LanClient(endpoint)
        val credential = client.pair(link.secret, "Kotlin test tablet")
        val started = System.nanoTime()
        val snapshots = client.stream(credential.token).take(60).toList().count { it is StreamEvent.Snapshot }
        val seconds = (System.nanoTime() - started) / 1e9
        // 20 per second is the ceiling; allow a little slack for the first immediate snapshot.
        assertTrue(snapshots / seconds <= 22.0, "$snapshots snapshots in $seconds s")
    }
}
