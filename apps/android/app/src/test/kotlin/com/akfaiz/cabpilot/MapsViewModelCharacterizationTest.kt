package com.akfaiz.cabpilot

import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.MapFixtures
import com.akfaiz.cabpilot.core.data.MapLibrary
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.PackageDispatcher
import com.akfaiz.cabpilot.core.PinnedTestServer
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.RoutedDispatcher
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.domain.VectorManifest
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import mockwebserver3.MockResponse
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import com.akfaiz.cabpilot.maps.MapsUiState
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText

/**
 * [MapsViewModel] with a real [MapLibrary] on a temp folder and a local
 * HTTPS server in place of the PC. The map is docs/protocol/fixtures/package.pmtiles, so [VectorPackage.verified]
 * really runs. It records what the view model does today. Not covered: cancelling a transfer in flight (timing).
 */
class MapsViewModelCharacterizationTest {
    @get:Rule val main = MainDispatcherRule()

    private lateinit var app: FakeApplication
    private lateinit var pc: PinnedTestServer
    private lateinit var routes: RoutedDispatcher
    private lateinit var vm: MapsViewModel
    private lateinit var directory: File
    private lateinit var library: MapLibrary
    private val session = PairedSession(FakeCredentials())
    /** What the fake PC's stream says; empty means the manager would talk to the local server instead. */
    private var pcEvents: List<StreamEvent> = emptyList()
    private val connections = ConnectionManager(
        lan = { if (pcEvents.isEmpty()) LanClient(it) else StreamingLanApi(pcEvents) },
        finder = FakeFinder(),
        clockMs = { System.nanoTime() / 1_000_000 },
    )

    private val manifest = MapFixtures.fixtureManifest()
    private val bytes = MapFixtures.fixturePackage.readBytes()
    private val token = "test-token-value"

    @Before
    fun setUp() {
        app = FakeApplication()
        pc = PinnedTestServer()
        routes = RoutedDispatcher()
        pc.server.dispatcher = routes
        directory = File(app.filesDir, "maps")
        library = MapLibrary(directory)
        vm = MapsViewModel(directory, library, { LanClient(it) }, session, connections)
        directory.mkdirs()
    }

    @After
    fun tearDown() {
        vm.viewModelScope.cancel()
        pc.close()
        app.cleanUp()
    }

    private val state get() = vm.state.value
    /** The device is paired with this PC, then asks it for its maps. */
    private fun refresh(paired: PairedServer) {
        session.pair(paired)
        vm.refresh()
    }

    private fun download(paired: PairedServer, item: AvailableMap) {
        session.pair(paired)
        vm.download(item)
    }

    private fun paired(pin: String = pc.pin, port: Int = pc.port) = PairedServer("sid", "My PC", pc.host, port, pin, "dev", token)

    private fun seed(m: VectorManifest = manifest, content: ByteArray = bytes): LocalMap {
        val file = File(directory, "${m.sha256}.pmtiles").apply { writeBytes(content) }
        return library.save(m, file)
    }

    private fun snapshot(m: VectorManifest = manifest, profile: ProfileRef? = m.profile, source: String? = m.sourceMapId) =
        TelemetrySnapshot(
            1, "s", 1, 0, GameStatus.DRIVING, GameKind.ETS2, Vehicle(), null, Navigation(),
            sourceMapId = source, profile = profile,
        )

    private fun startAndWaitForSaved(count: Int) {
        vm.start()
        awaitUntil(message = "$count saved maps") { state.saved.size == count }
    }

    /**
     * Starts with nothing saved. The list is empty before the library is read as well, so its size cannot tell
     * that the read is over; with a PC paired, `resuming` can.
     */
    private fun startAndWaitForEmptyLibrary() {
        session.pair(paired())
        vm.start()
        awaitUntil(message = "the library was read") { !state.resuming }
        assertEquals(0, state.saved.size)
    }

    // ---- starting ----

    @Test
    fun it_starts_empty() {
        assertEquals(MapsUiState(), state)
        assertNull(state.available)
        assertEquals(0f, state.progress, 0f)
    }

    @Test
    fun start_lists_the_saved_maps_and_cleans_unusable_files_first() {
        seed()
        val stray = File(directory, "${"a".repeat(64)}.pmtiles").apply { writeBytes(byteArrayOf(1)) }
        val unrelated = File(directory, "notes.txt").apply { writeText("keep") }
        startAndWaitForSaved(1)
        assertEquals(manifest.sha256, state.saved.single().manifest.sha256)
        assertFalse("a package without a manifest is removed", stray.exists())
        assertTrue("files with other names are left alone", unrelated.exists())
    }

    @Test
    fun start_does_its_work_only_once() {
        startAndWaitForEmptyLibrary()
        seed()
        vm.start()
        Thread.sleep(200)
        assertEquals(0, state.saved.size)
    }

    @Test
    fun start_opens_the_map_last_opened_while_a_pc_is_paired() {
        seed()
        session.pair(paired())
        // Every state is kept: the map can be open before this thread looks again.
        val seen = CopyOnWriteArrayList<MapsUiState>()
        val recorder = CoroutineScope(Dispatchers.Unconfined).launch { vm.state.collect { seen += it } }
        vm.start()
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        recorder.cancel()
        assertTrue("neither the map nor the library is Home yet", seen.any { it.resuming && it.opened == null })
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
        assertFalse(state.resuming)
    }

    @Test
    fun start_opens_nothing_without_a_pairing_or_without_a_saved_map() {
        session.pair(paired())
        vm.start()
        awaitUntil(message = "the library was read") { !state.resuming }
        assertNull(state.opened)
        assertNull(state.opening)

        session.forget()
        val unpaired = MapsViewModel(directory, library, { LanClient(it) }, session, connections)
        seed()
        unpaired.start()
        awaitUntil(message = "saved maps") { unpaired.state.value.saved.size == 1 }
        assertFalse(unpaired.state.value.resuming)
        assertNull(unpaired.state.value.opening)
        unpaired.viewModelScope.cancel()
    }

    @Test
    fun a_damaged_map_at_start_leads_to_the_library_and_says_so() {
        seed(content = bytes.copyOf().also { it[it.size / 2] = (it[it.size / 2] + 1).toByte() })
        session.pair(paired())
        vm.start()
        awaitUntil(message = "refused") { state.problem != null && !state.resuming }
        assertNull(state.opened)
        assertEquals(0, state.saved.size)
    }

    // ---- the PC's list ----

    private fun listOnPc(vararg maps: AvailableMap) {
        routes.on("/api/v1/maps") { request ->
            assertEquals("Bearer $token", request.headers["Authorization"])
            routes.json(200, Json.encodeToString(ListSerializer(AvailableMap.serializer()), maps.toList()).let { """{"maps":$it}""" })
        }
    }

    @Test
    fun refresh_keeps_only_maps_of_the_schema_version_it_reads() {
        listOnPc(MapFixtures.available(manifest), MapFixtures.available(manifest, schemaVersion = 2).copy(mapId = "other"))
        refresh(paired())
        awaitUntil(message = "the list") { state.available != null }
        assertEquals(listOf(manifest.mapId), state.available?.map { it.mapId })
        assertFalse(state.listFailed)
        assertNull(state.problem)
    }

    @Test
    fun a_pc_that_does_not_answer_sets_listFailed_and_no_problem() {
        val port = pc.port
        pc.close()
        refresh(paired(port = port))
        awaitUntil(message = "listFailed") { state.listFailed }
        assertNull(state.problem)
        assertNull(state.available)
        pc = PinnedTestServer()
    }

    @Test
    fun the_other_failures_of_the_list_are_worded_by_kind() {
        fun problemFor(pin: String = pc.pin): UiText? {
            refresh(paired(pin = pin))
            awaitUntil(message = "a problem") { state.problem != null }
            return state.problem
        }
        routes.on("/api/v1/maps") { routes.json(500, "{}") }
        assertEquals(uiText(R.string.error_refused, 500), problemFor())
        routes.on("/api/v1/maps") { routes.json(401, """{"code":"unauthorized"}""") }
        assertEquals(uiText(R.string.error_refused, 401), problemFor())
        routes.on("/api/v1/maps") { routes.json(200, "<html>") }
        assertEquals(uiText(R.string.error_protocol), problemFor())
        assertEquals(uiText(R.string.error_pin_mismatch), problemFor(pin = pc.wrongPin))
    }

    @Test
    fun a_new_refresh_clears_the_old_problem_and_listFailed_before_it_asks() {
        routes.on("/api/v1/maps") { routes.json(500, "{}") }
        refresh(paired())
        awaitUntil(message = "a problem") { state.problem != null }
        listOnPc(MapFixtures.available(manifest))
        refresh(paired())
        awaitUntil(message = "the list") { state.available != null }
        assertNull(state.problem)
    }

    // ---- opening, deleting, closing ----

    @Test
    fun opening_a_saved_map_verifies_it_then_shows_it_and_marks_it_as_opened() {
        val saved = seed()
        startAndWaitForSaved(1)
        vm.open(saved)
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        assertEquals(manifest, state.opened?.manifest)
        assertNull(state.problem)
        assertEquals(1, state.saved.size)
    }

    @Test
    fun a_map_whose_bytes_no_longer_match_is_damaged_and_deleted_from_the_library() {
        val saved = seed()
        startAndWaitForSaved(1)
        File(directory, "${manifest.sha256}.pmtiles").writeBytes(ByteArray(bytes.size)) // same size, other bytes
        vm.open(saved)
        awaitUntil(message = "the problem") { state.problem != null && state.opening == null }
        assertEquals(uiText(R.string.maps_damaged), state.problem)
        assertNull(state.opened)
        assertEquals(0, state.saved.size)
        assertFalse(File(directory, "${manifest.sha256}.pmtiles").exists())
    }

    @Test
    fun a_file_with_the_right_digest_that_is_not_an_archive_cannot_be_opened() {
        val junk = ByteArray(300) { it.toByte() }
        val junkManifest = MapFixtures.manifestFor(junk, mapId = "blake3:junk")
        val saved = seed(junkManifest, junk)
        startAndWaitForSaved(1)
        vm.open(saved)
        awaitUntil(message = "the problem") { state.problem != null && state.opening == null }
        assertEquals(uiText(R.string.maps_cannot_open), state.problem)
        assertNull(state.opened)
        assertEquals("it stays in the library", 1, state.saved.size)
    }

    @Test
    fun deleting_removes_the_map_from_the_library_and_the_list_but_not_from_the_screen() {
        val saved = seed()
        startAndWaitForSaved(1)
        vm.open(saved)
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        vm.delete(saved)
        assertEquals(0, state.saved.size)
        assertFalse(File(directory, "${manifest.sha256}.pmtiles").exists())
        assertNotNull("the open map stays on screen", state.opened)
    }

    @Test
    fun close_leaves_no_map_open() {
        val saved = seed()
        startAndWaitForSaved(1)
        vm.open(saved)
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        vm.close()
        assertNull(state.opened)
    }

    // ---- following the game ----

    @Test
    fun follow_does_nothing_for_stale_data_no_data_or_a_snapshot_that_names_no_profile_and_no_inputs() {
        seed()
        startAndWaitForSaved(1)
        vm.follow(snapshot(), live = false)
        vm.follow(null, live = true)
        vm.follow(snapshot(profile = null, source = null), live = true)
        Thread.sleep(200)
        assertNull(state.opened)
        assertNull(state.opening)
    }

    @Test
    fun follow_opens_the_saved_map_built_for_the_running_profile_and_inputs() {
        seed()
        startAndWaitForSaved(1)
        vm.follow(snapshot(), live = true)
        awaitUntil(message = "opened") { state.opened != null }
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
    }

    @Test
    fun a_closed_map_is_not_opened_again_for_the_same_profile_and_inputs_until_they_change() {
        seed()
        startAndWaitForSaved(1)
        vm.follow(snapshot(), live = true)
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        vm.close()
        vm.follow(snapshot(), live = true)
        Thread.sleep(200)
        assertNull("the person closed it", state.opened)
        // Same inputs, another profile name: a new key, and the saved map is chosen again.
        vm.follow(snapshot(profile = ProfileRef("AAAA", "Other")), live = true)
        awaitUntil(message = "opened again") { state.opened != null }
    }

    @Test
    fun follow_uses_the_view_models_own_saved_list_which_a_file_appearing_does_not_refresh() {
        startAndWaitForEmptyLibrary()
        vm.follow(snapshot(), live = true)
        Thread.sleep(100)
        assertNull(state.opened)
        library.save(manifest, File(directory, "${manifest.sha256}.pmtiles").apply { writeBytes(bytes) })
        // The saved list in the state is stale until something refreshes it (a download or an open does).
        vm.follow(snapshot(), live = true)
        Thread.sleep(100)
        assertNull("the state's own list was not refreshed", state.opened)
    }

    @Test
    fun a_saved_map_of_another_game_is_never_chosen_even_when_profile_and_inputs_match() {
        val junk = ByteArray(300) { it.toByte() }
        val ats = MapFixtures.manifestFor(junk, mapId = "blake3:ats", game = "ats")
        seed(ats, junk)
        startAndWaitForSaved(1)
        vm.follow(snapshot(ats), live = true) // the snapshot says ets2; the saved map is ats
        Thread.sleep(200)
        assertNull(state.opened)
        assertNull(state.opening)
    }

    // ---- downloading ----

    private fun servePc(m: VectorManifest = manifest) {
        routes.on("/api/v1/maps/${m.mapId}/manifest") { routes.json(200, Json.encodeToString(VectorManifest.serializer(), m)) }
        val packageServer = PackageDispatcher(bytes, m.etag)
        routes.on("/api/v1/maps/${m.mapId}/package") { packageServer.dispatch(it) }
    }

    @Test
    fun a_download_is_checked_against_the_listing_saved_verified_and_opened() {
        servePc()
        download(paired(), MapFixtures.available(manifest))
        awaitUntil(message = "the download to finish") { state.opened != null && state.downloading == null }
        assertEquals(manifest, state.opened?.manifest)
        assertEquals(listOf(manifest.sha256), state.saved.map { it.manifest.sha256 })
        assertEquals(1f, state.progress, 0f)
        assertNull(state.problem)
        assertTrue(File(directory, "${manifest.sha256}.pmtiles").isFile)
    }

    @Test
    fun a_manifest_that_differs_from_the_listing_stops_the_download_before_any_package_is_fetched() {
        servePc()
        download(paired(), MapFixtures.available(manifest).copy(sourceMapId = "blake3:other"))
        awaitUntil(message = "the problem") { state.problem != null && state.downloading == null }
        assertEquals(uiText(R.string.maps_changed), state.problem)
        assertTrue(routes.requests.none { it.url.encodedPath.endsWith("/package") })
        assertNull(state.opened)
    }

    @Test
    fun a_listing_with_another_size_or_digest_is_also_refused_as_changed() {
        servePc()
        download(paired(), MapFixtures.available(manifest).copy(packageSize = manifest.packageSize + 1))
        awaitUntil(message = "the problem") { state.problem != null && state.downloading == null }
        assertEquals(uiText(R.string.maps_changed), state.problem)
    }

    @Test
    fun a_failed_package_request_is_worded_by_kind_and_the_downloading_flag_is_always_cleared() {
        routes.on("/api/v1/maps/${manifest.mapId}/manifest") { routes.json(200, Json.encodeToString(VectorManifest.serializer(), manifest)) }
        routes.on("/api/v1/maps/${manifest.mapId}/package") { MockResponse.Builder().code(503).build() }
        download(paired(), MapFixtures.available(manifest))
        awaitUntil(message = "the problem") { state.problem != null && state.downloading == null }
        assertEquals(uiText(R.string.error_refused, 503), state.problem)
        assertNull(state.opened)
    }

    @Test
    fun a_package_that_fails_its_digest_is_not_published_and_the_fallback_wording_is_used() {
        routes.on("/api/v1/maps/${manifest.mapId}/manifest") { routes.json(200, Json.encodeToString(VectorManifest.serializer(), manifest)) }
        // A package that fails its digest check: IOException is not a LanException, so the fallback wording is used.
        val bad = PackageDispatcher(bytes, manifest.etag).apply { corruptFrom = 10 }
        routes.on("/api/v1/maps/${manifest.mapId}/package") { bad.dispatch(it) }
        download(paired(), MapFixtures.available(manifest))
        awaitUntil(message = "the problem") { state.problem != null && state.downloading == null }
        assertEquals(uiText(R.string.maps_download_failed), state.problem)
        assertFalse(File(directory, "${manifest.sha256}.pmtiles").exists())
    }

    @Test
    fun a_download_that_starts_clears_the_old_problem_and_shows_the_map_being_fetched() {
        refresh(paired()) // the PC has no routes: a 404 gives a problem
        awaitUntil(message = "a problem") { state.problem != null }
        val gate = java.util.concurrent.CountDownLatch(1)
        routes.on("/api/v1/maps/${manifest.mapId}/manifest") {
            gate.await(10, java.util.concurrent.TimeUnit.SECONDS)
            routes.json(200, Json.encodeToString(VectorManifest.serializer(), manifest))
        }
        val item = MapFixtures.available(manifest)
        download(paired(), item)
        assertNull(state.problem)
        assertEquals(item, state.downloading)
        assertEquals(0f, state.progress, 0f)
        gate.countDown()
        awaitUntil(message = "the download to end") { state.downloading == null }
    }

    @Test
    fun without_a_paired_pc_listing_and_downloading_do_nothing() {
        vm.refresh()
        vm.download(MapFixtures.available(manifest))
        assertEquals(0, routes.requests.size)
        assertEquals(MapsUiState(), state)
    }

    @Test
    fun the_saved_map_for_the_game_that_runs_opens_by_itself_when_the_connection_reports_it() {
        seed()
        startAndWaitForSaved(1)
        pcEvents = listOf(StreamEvent.Hello(1, "sid", "dev"), StreamEvent.Snapshot(snapshot()))
        session.pair(paired())
        connections.start(vm.viewModelScope, paired(), onMoved = {}, onRoute = {})
        awaitUntil(message = "the map opened by itself") { state.opened != null }
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
        connections.stop()
    }

    @Test
    fun a_connection_that_reports_a_different_game_opens_nothing() {
        seed()
        startAndWaitForSaved(1)
        pcEvents = listOf(StreamEvent.Hello(1, "sid", "dev"), StreamEvent.Snapshot(snapshot(profile = ProfileRef("other", "Other"), source = "blake3:other")))
        session.pair(paired())
        connections.start(vm.viewModelScope, paired(), onMoved = {}, onRoute = {})
        awaitUntil(message = "connected") { connections.state.value.snapshot != null }
        Thread.sleep(200)
        assertNull(state.opened)
        connections.stop()
    }

    // ---- leaving ----

    @Test
    fun forgetting_the_pc_drops_everything_about_it_but_keeps_the_saved_maps_and_forgets_what_was_chosen() {
        seed()
        startAndWaitForSaved(1)
        listOnPc(MapFixtures.available(manifest))
        refresh(paired())
        awaitUntil(message = "the list") { state.available != null }
        vm.follow(snapshot(), live = true)
        awaitUntil(message = "opened") { state.opened != null && state.opening == null }
        session.forget()
        assertEquals(MapsUiState(saved = state.saved), state)
        assertEquals(1, state.saved.size)
        // The choice was forgotten: the same game data opens the map again.
        vm.follow(snapshot(), live = true)
        awaitUntil(message = "opened again") { state.opened != null }
    }

    @Test
    fun cancelling_when_nothing_is_downloading_does_nothing() {
        vm.cancelDownload()
        assertEquals(MapsUiState(), state)
    }
}
