package com.akfaiz.cabpilot

import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.MapFixtures
import com.akfaiz.cabpilot.core.PackageDispatcher
import com.akfaiz.cabpilot.core.PinnedTestServer
import com.akfaiz.cabpilot.core.RoutedDispatcher
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.data.MapLibrary
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.MapList
import com.akfaiz.cabpilot.core.domain.MapStanding
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.ui.map.MapUpdate
import com.akfaiz.cabpilot.ui.uiText
import java.io.File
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

/** A map the PC has built again is offered in the place of the one saved here, and takes it when asked. */
class MapUpdateTest {
    @get:Rule val main = MainDispatcherRule()

    private lateinit var app: FakeApplication
    private lateinit var pc: PinnedTestServer
    private lateinit var routes: RoutedDispatcher
    private lateinit var library: MapLibrary
    private lateinit var directory: File
    private lateinit var vm: MapsViewModel
    private val session = PairedSession(FakeCredentials())
    private val connections = ConnectionManager(
        lan = { StreamingLanApi(listOf(StreamEvent.Hello(1, "sid", "dev"))) },
        finder = FakeFinder(),
        clockMs = { System.nanoTime() / 1_000_000 },
    )

    private val bytes = MapFixtures.fixturePackage.readBytes()
    private val manifest = MapFixtures.fixtureManifest()

    /** The same archive with a byte after its end: another package, and as good. */
    private val newerBytes = bytes + 0
    private val newer = MapFixtures.manifestFor(newerBytes, mapId = manifest.mapId, sourceMapId = manifest.sourceMapId, profile = manifest.profile)

    @Before
    fun setUp() {
        app = FakeApplication()
        pc = PinnedTestServer()
        routes = RoutedDispatcher()
        pc.server.dispatcher = routes
        directory = File(app.filesDir, "maps").apply { mkdirs() }
        library = MapLibrary(directory)
        vm = MapsViewModel(directory, library, { LanClient(it) }, session, connections)
    }

    @After
    fun tearDown() {
        connections.stop()
        vm.cancelAndWait()
        pc.close()
        app.cleanUp()
    }

    private val state get() = vm.state.value
    private val paired get() = PairedServer("sid", "My PC", pc.host, pc.port, pc.pin, "dev", "test-token-value")

    private fun seed(m: VectorManifest = manifest, content: ByteArray = bytes): LocalMap =
        library.save(m, File(directory, "${m.sha256}.pmtiles").apply { writeBytes(content) })

    private fun offer(vararg maps: AvailableMap) =
        routes.on("/api/v1/maps") { routes.json(200, Json.encodeToString(MapList.serializer(), MapList(maps.toList()))) }

    private fun serve(m: VectorManifest = newer, content: ByteArray = newerBytes) {
        routes.on("/api/v1/maps/${m.mapId}/manifest") { routes.json(200, Json.encodeToString(VectorManifest.serializer(), m)) }
        val packages = PackageDispatcher(content, m.etag)
        routes.on("/api/v1/maps/${m.mapId}/package") { packages.dispatch(it) }
    }

    /** The app is paired and started, with the map last looked at on screen. */
    private fun openLast() {
        session.pair(paired)
        vm.start()
        awaitUntil(message = "the map opened") { state.opened != null && state.opening == null }
    }

    private fun awaitStanding(message: String, wanted: (MapStanding?) -> Boolean) = awaitUntil(message = message) { wanted(state.standing) }

    private fun mapUpdate() = MapUpdate.of(state, {}, {}, {})

    @Test
    fun while_the_pc_is_connected_its_maps_are_looked_at_without_being_asked() {
        seed()
        offer(MapFixtures.available(newer))
        openLast()
        Thread.sleep(200)
        assertNull("not without a connection", state.available)
        connections.start(vm.viewModelScope, paired, onMoved = {}, onRoute = {})
        awaitStanding("the update is offered") { it == MapStanding.Newer(MapFixtures.available(newer)) }
        assertTrue(routes.requests.none { it.url.encodedPath.endsWith("/package") })
    }

    @Test
    fun a_look_that_fails_says_nothing() {
        seed()
        openLast()
        connections.start(vm.viewModelScope, paired, onMoved = {}, onRoute = {})
        awaitUntil(message = "the PC was asked") { routes.requests.any { it.url.encodedPath == "/api/v1/maps" } }
        Thread.sleep(200)
        assertNull(state.problem)
        assertFalse(state.listFailed)
        assertNull(mapUpdate())
    }

    @Test
    fun an_update_takes_the_place_of_the_open_map_also_when_the_mods_have_changed() {
        // Saved from other mods, so the library alone would keep both.
        val old = manifest.copy(sourceMapId = "blake3:before")
        seed()
        openLast()
        library.delete(manifest.sha256)
        library.save(old, File(directory, "${old.sha256}.pmtiles").apply { writeBytes(bytes) })
        offer(MapFixtures.available(newer))
        serve()
        vm.refresh()
        awaitStanding("the update is offered") { it is MapStanding.Newer }
        vm.update(manifest.sha256)
        assertNotNull("the old map stays on screen meanwhile", state.opened)
        awaitUntil(message = "the newer map is open") { state.opened?.manifest?.sha256 == newer.sha256 && state.downloading == null }
        assertEquals(listOf(newer.sha256), state.saved.map { it.manifest.sha256 })
        assertEquals(listOf(newer.sha256), library.list().map { it.manifest.sha256 })
        awaitStanding("nothing more to say") { it == null }
        assertNull(mapUpdate())
    }

    @Test
    fun the_update_of_a_map_that_is_not_on_screen_leaves_the_one_that_is() {
        val junk = ByteArray(300) { it.toByte() }
        val other = seed(MapFixtures.manifestFor(junk, mapId = "blake3:other", profile = ProfileRef("46696E6E", "Finn")), junk)
        seed()
        openLast()
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
        // The PC has a newer map only for the other profile. Its package says what the fixture's does, so it is named after that.
        val update = MapFixtures.available(newer).copy(profile = other.manifest.profile)
        offer(update)
        vm.refresh()
        awaitUntil(message = "the update is offered") { state.standings[other.manifest.sha256] == MapStanding.Newer(update) }
        assertNull("nothing is said on the map", mapUpdate())
        serve()
        vm.update(other.manifest.sha256)
        awaitUntil(message = "the update is here") { state.saved.any { it.manifest.sha256 == newer.sha256 } && state.downloading == null }
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
        assertFalse(state.saved.any { it.manifest.sha256 == other.manifest.sha256 })
    }

    @Test
    fun an_update_that_fails_keeps_the_map_and_is_offered_again() {
        seed()
        openLast()
        offer(MapFixtures.available(newer))
        serve()
        routes.on("/api/v1/maps/${newer.mapId}/package") { MockResponse.Builder().code(503).build() }
        vm.refresh()
        awaitStanding("the update is offered") { it is MapStanding.Newer }
        vm.update(manifest.sha256)
        awaitUntil(message = "the problem") { state.updateProblem != null && state.downloading == null }
        assertEquals(uiText(R.string.error_refused, 503), state.updateProblem)
        assertNull("the library's own problem is another", state.problem)
        assertEquals(manifest.sha256, state.opened?.manifest?.sha256)
        assertEquals(listOf(manifest.sha256), library.list().map { it.manifest.sha256 })
        assertEquals(true, mapUpdate()?.ready)
        serve()
        vm.update(manifest.sha256)
        awaitUntil(message = "the second try") { state.opened?.manifest?.sha256 == newer.sha256 }
        assertNull(state.updateProblem)
    }

    @Test
    fun what_was_put_off_is_not_said_again_until_there_is_something_else_to_say() {
        seed()
        openLast()
        offer(MapFixtures.available(manifest).copy(builtMs = 1, outdated = true))
        vm.refresh()
        awaitStanding("it is out of date") { it == MapStanding.Outdated }
        assertEquals(false, mapUpdate()?.ready)
        vm.putOffUpdate()
        assertNull(mapUpdate())
        assertEquals("the library still says it", MapStanding.Outdated, state.standing)
        offer(MapFixtures.available(newer))
        vm.refresh()
        awaitStanding("built again") { it is MapStanding.Newer }
        assertEquals(true, mapUpdate()?.ready)
    }

    @Test
    fun only_a_map_with_an_update_can_be_updated() {
        seed()
        openLast()
        vm.update(manifest.sha256)
        assertNull(state.downloading)
        assertTrue(routes.requests.isEmpty())
    }
}
