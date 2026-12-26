package com.akfaiz.cabpilot

import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.ControlsState
import com.akfaiz.cabpilot.core.domain.DiscoveredServer
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.info
import com.akfaiz.cabpilot.core.PinnedTestServer
import com.akfaiz.cabpilot.core.RoutedDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import mockwebserver3.MockResponse
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import com.akfaiz.cabpilot.connection.CheckpointsAnswer
import com.akfaiz.cabpilot.connection.AppUiState
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText

/**
 * [ConnectionViewModel] against a local HTTPS/WebSocket server that stands
 * in for the PC. It records what the view model does today.
 *
 * The credential store and the server finder are fakes ([FakeCredentials], [FakeFinder]): the Android Keystore and
 * NSD do not exist on the JVM. The PC is the local server.
 *
 * Test data is made up; the certificate is generated per test and the token is not a credential.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectionViewModelCharacterizationTest {
    @get:Rule val main = MainDispatcherRule()

    private lateinit var app: FakeApplication
    private lateinit var pc: PinnedTestServer
    private lateinit var routes: RoutedDispatcher
    private lateinit var vm: ConnectionViewModel
    private val credentials = FakeCredentials()
    private val finder = FakeFinder()

    private val serverId = "0123456789abcdef0123456789abcdef"
    private val token = "test-token-value"

    @Before
    fun setUp() {
        app = FakeApplication()
        pc = PinnedTestServer()
        routes = RoutedDispatcher()
        pc.server.dispatcher = routes
        vm = newViewModel()
    }

    @After
    fun tearDown() {
        runCatching { vm.setLocalNetworkAllowed(false) }
        vm.cancelAndWait()
        pc.close()
        app.cleanUp()
    }

    private val state get() = vm.state.value
    private val scheduler get() = main.dispatcher.scheduler

    private fun linkText(
        host: String = pc.host,
        port: Int = pc.port,
        pin: String = pc.pin,
        id: String = serverId,
        secret: String = "test-only_secret",
    ) = "cabpilot://pair?v=1&id=$id&host=$host&port=$port&fp=$pin&s=$secret"

    private fun paired(pin: String = pc.pin, port: Int = pc.port) =
        PairedServer(serverId, "My PC", pc.host, port, pin, "dev-1", token)

    private fun newViewModel() = ConnectionViewModel(
        session = PairedSession(credentials),
        lan = { LanClient(it) },
        connections = ConnectionManager({ LanClient(it) }, finder, clockMs = { System.nanoTime() / 1_000_000 }),
        deviceName = { "Test Tablet" },
    )

    /** The device was paired before the app started: the store holds the PC and a new view model reads it. */
    private fun setPaired(server: PairedServer?) {
        vm.cancelAndWait()
        credentials.stored = server
        vm = newViewModel()
    }

    private fun info(id: String = serverId, name: String = "My PC") =
        """{"serverId":"$id","apiMajor":1,"schemaVersion":1,"displayName":"$name"}"""

    private fun hello() = """{"type":"hello","schemaVersion":1,"serverId":"$serverId","deviceId":"dev-1"}"""

    private fun snapshot(sequence: Int, status: String = "driving") =
        """{"type":"telemetry.snapshot","schemaVersion":1,"sessionId":"s1","sequence":$sequence,"timestampMs":1000,""" +
            """"gameStatus":"$status","game":"ets2","vehicle":{"speedMps":12.5},"navigation":{}}"""

    private fun upgrade(onOpen: (WebSocket) -> Unit): MockResponse =
        MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = onOpen(webSocket)
        }).build()

    private fun streamAnswers(vararg answers: () -> MockResponse) {
        var n = 0
        routes.on("/api/v1/stream") { answers[minOf(n++, answers.size - 1)]() }
    }

    private fun connect(server: PairedServer = paired()) {
        setPaired(server)
        vm.setLocalNetworkAllowed(true)
    }

    private fun streamRequests() = routes.requests.count { it.url.encodedPath == "/api/v1/stream" }

    // ---- start-up and pairing offers ----

    @Test
    fun it_starts_loaded_and_unpaired_with_the_live_state_connecting_and_offline() {
        assertEquals(AppUiState(loaded = true), state)
        assertEquals(LinkState.CONNECTING, state.live.link)
        assertEquals(Freshness.OFFLINE, state.live.freshness)
    }

    @Test
    fun a_link_from_outside_waits_until_it_is_taken() {
        vm.offerIncomingLink("whatever")
        assertTrue(state.hasIncomingLink)
        assertNull(state.problem)
        assertEquals(0, routes.requests.size)
    }

    @Test
    fun taking_a_link_clears_the_flag_and_submits_it_and_taking_again_does_nothing() {
        vm.offerIncomingLink("not a link")
        vm.takeIncomingLink()
        assertFalse(state.hasIncomingLink)
        assertEquals(uiText(R.string.error_not_pairing_code), state.problem)
        vm.cancelOffer()
        vm.takeIncomingLink()
        assertNull(state.problem)
    }

    @Test
    fun a_newer_incoming_link_replaces_an_older_one() {
        vm.offerIncomingLink("not a link")
        vm.offerIncomingLink("cabpilot://pair?v=1")
        vm.takeIncomingLink()
        assertEquals(uiText(R.string.error_damaged_code), state.problem)
    }

    @Test
    fun showProblem_sets_the_problem_and_cancelOffer_clears_it_with_the_offer() {
        vm.showProblem(UiText.Raw("camera is busy"))
        assertEquals(UiText.Raw("camera is busy"), state.problem)
        vm.cancelOffer()
        assertNull(state.problem)
        assertNull(state.offer)
    }

    @Test
    fun a_text_that_is_not_a_pairing_link_says_so_and_a_damaged_link_says_damaged() {
        vm.submitLink("https://example.com")
        assertEquals(uiText(R.string.error_not_pairing_code), state.problem)
        vm.submitLink("cabpilot://pair?v=1&id=short")
        assertEquals(uiText(R.string.error_damaged_code), state.problem)
        vm.submitLink("cabpilot://pair?v=2")
        assertEquals(uiText(R.string.error_damaged_code), state.problem)
        assertFalse(state.busy)
        assertEquals(0, routes.requests.size)
    }

    // ---- looking at a PC ----

    @Test
    fun a_good_link_reaches_the_pc_with_its_pinned_key_and_offers_it_by_its_display_name() {
        routes.on("/api/v1/server/info") { routes.json(200, info(name = "Workshop PC")) }
        vm.submitLink(linkText())
        awaitUntil(message = "an offer") { state.offer != null }
        val offer = requireNotNull(state.offer)
        assertEquals("Workshop PC", offer.serverName)
        assertEquals(serverId, offer.link.serverId)
        assertEquals(pc.host, offer.link.host)
        assertFalse(state.busy)
        assertNull(state.problem)
        assertNull(routes.requests.single().headers["Authorization"])
    }

    @Test
    fun the_text_is_trimmed_before_it_is_read() {
        routes.on("/api/v1/server/info") { routes.json(200, info()) }
        vm.submitLink("  ${linkText()}\n")
        awaitUntil(message = "an offer") { state.offer != null }
    }

    @Test
    fun a_host_override_replaces_the_link_host_for_the_request_and_in_the_offer() {
        routes.on("/api/v1/server/info") { routes.json(200, info()) }
        // 192.0.2.1 is reserved for documentation and is never reachable; the override must be the one used.
        vm.submitLink(linkText(host = "192.0.2.1"), hostOverride = " ${pc.host} ")
        awaitUntil(message = "an offer") { state.offer != null }
        assertEquals(pc.host, requireNotNull(state.offer).link.host)
    }

    @Test
    fun a_blank_host_override_is_ignored() {
        routes.on("/api/v1/server/info") { routes.json(200, info()) }
        vm.submitLink(linkText(), hostOverride = "   ")
        awaitUntil(message = "an offer") { state.offer != null }
    }

    @Test
    fun a_pc_with_another_server_id_is_refused_as_the_wrong_pc() {
        routes.on("/api/v1/server/info") { routes.json(200, info(id = "f".repeat(32))) }
        vm.submitLink(linkText())
        awaitUntil(message = "a problem") { state.problem != null }
        assertEquals(uiText(R.string.error_wrong_pc), state.problem)
        assertNull(state.offer)
        assertFalse(state.busy)
    }

    @Test
    fun the_problems_of_looking_at_a_pc_are_worded_by_kind() {
        fun problemFor(text: String): UiText? {
            vm.cancelOffer()
            vm.submitLink(text)
            awaitUntil(message = "a problem") { state.problem != null && !state.busy }
            return state.problem
        }
        routes.on("/api/v1/server/info") { routes.json(500, "{}") }
        assertEquals(uiText(R.string.error_refused, 500), problemFor(linkText()))
        routes.on("/api/v1/server/info") { routes.json(200, "<html>") }
        assertEquals(uiText(R.string.error_protocol), problemFor(linkText()))
        assertEquals(uiText(R.string.error_pin_mismatch), problemFor(linkText(pin = pc.wrongPin)))
    }

    @Test
    fun a_pc_that_is_off_is_unreachable() {
        val port = pc.port
        pc.close()
        vm.submitLink(linkText(port = port))
        awaitUntil(message = "a problem") { state.problem != null }
        assertEquals(uiText(R.string.error_unreachable), state.problem)
        pc = PinnedTestServer()
    }

    @Test
    fun a_second_link_while_busy_is_dropped() {
        val gate = java.util.concurrent.CountDownLatch(1)
        routes.on("/api/v1/server/info") {
            gate.await(10, java.util.concurrent.TimeUnit.SECONDS)
            routes.json(200, info())
        }
        vm.submitLink(linkText())
        awaitUntil(message = "busy") { state.busy }
        vm.submitLink("not a link")
        assertNull("the second link was not even read", state.problem)
        gate.countDown()
        awaitUntil(message = "an offer") { state.offer != null }
    }

    @Test
    fun looking_at_a_pc_clears_the_earlier_problem() {
        routes.on("/api/v1/server/info") { routes.json(200, info()) }
        vm.showProblem(UiText.Raw("old"))
        vm.submitLink(linkText())
        awaitUntil(message = "an offer") { state.offer != null }
        assertNull(state.problem)
    }

    // ---- confirming a pairing ----

    private fun offerFor(link: String = linkText()) {
        routes.on("/api/v1/server/info") { routes.json(200, info()) }
        vm.submitLink(link)
        awaitUntil(message = "an offer") { state.offer != null }
    }

    @Test
    fun confirming_without_an_offer_does_nothing() {
        vm.confirmPairing()
        assertEquals(0, routes.requests.size)
        assertEquals(AppUiState(loaded = true), state)
    }

    @Test
    fun confirming_sends_the_secret_and_the_device_name_and_a_refusal_ends_the_offer_with_a_reason() {
        offerFor()
        var body: String? = null
        routes.on("/api/v1/pair") { request ->
            body = request.body?.utf8()
            routes.json(403, """{"code":"pairing_denied"}""")
        }
        vm.confirmPairing()
        awaitUntil(message = "a problem") { state.problem != null }
        assertEquals(uiText(R.string.error_pairing_denied), state.problem)
        assertNull("the offer is gone", state.offer)
        assertFalse(state.busy)
        assertNull(state.paired)
        val sent = requireNotNull(body)
        assertTrue(sent.contains("\"secret\":\"test-only_secret\""))
        assertTrue(sent.contains("\"deviceName\":"))
        assertTrue("nothing was stored", app.prefs("paired_server").values.isEmpty())
    }

    @Test
    fun each_pairing_error_code_has_its_own_wording_and_others_show_the_status() {
        fun problemFor(code: String, status: Int): UiText? {
            offerFor()
            routes.on("/api/v1/pair") { routes.json(status, """{"code":"$code"}""") }
            vm.confirmPairing()
            awaitUntil(message = "a problem for $code") { state.problem != null && !state.busy }
            return state.problem.also { vm.cancelOffer() }
        }
        assertEquals(uiText(R.string.error_pairing_unavailable), problemFor("pairing_unavailable", 409))
        assertEquals(uiText(R.string.error_pairing_rejected), problemFor("pairing_rejected", 403))
        assertEquals(uiText(R.string.error_pairing_denied), problemFor("pairing_denied", 403))
        assertEquals(uiText(R.string.error_too_many_devices), problemFor("too_many_devices", 403))
        assertEquals(uiText(R.string.error_too_many_connections), problemFor("too_many_connections", 429))
        assertEquals(uiText(R.string.error_refused, 418), problemFor("teapot", 418))
        assertEquals(uiText(R.string.error_refused, 401), problemFor("unauthorized", 401))
    }

    @Test
    fun cancelling_while_the_pc_is_asked_ends_the_offer_and_a_late_yes_pairs_nothing() {
        offerFor()
        val gate = java.util.concurrent.CountDownLatch(1)
        routes.on("/api/v1/pair") {
            gate.await(10, java.util.concurrent.TimeUnit.SECONDS)
            routes.json(200, """{"deviceId":"d1","token":"issued-token"}""")
        }
        vm.confirmPairing()
        awaitUntil(message = "the PC to be asked") { routes.requests.any { it.url.encodedPath == "/api/v1/pair" } }
        assertTrue(state.busy)
        vm.cancelOffer()
        assertEquals(AppUiState(loaded = true), state)
        gate.countDown()
        // Another code can be used at once, and the answer to the first changes nothing.
        offerFor()
        assertNull(state.paired)
        assertNull(state.problem)
        assertFalse(state.busy)
        assertNull(credentials.stored)
    }

    // ---- forgetting ----

    @Test
    fun forgetting_the_pc_clears_the_store_and_returns_to_an_empty_loaded_state() {
        setPaired(paired())
        vm.forgetServer()
        assertEquals(AppUiState(loaded = true), state)
        assertNull(credentials.stored)
        assertEquals(1, credentials.clears)
    }

    @Test
    fun confirming_stores_the_credential_and_the_device_is_paired() {
        offerFor()
        var body: String? = null
        routes.on("/api/v1/pair") { request ->
            body = request.body?.utf8()
            routes.json(200, """{"deviceId":"d1","token":"issued-token"}""")
        }
        vm.confirmPairing()
        awaitUntil(message = "paired") { state.paired != null }
        val expected = PairedServer(serverId, "My PC", pc.host, pc.port, pc.pin, "d1", "issued-token")
        assertEquals(AppUiState(loaded = true, paired = expected.info()), state)
        assertEquals(expected, credentials.stored)
        assertEquals(1, credentials.saves)
        assertEquals("""{"secret":"test-only_secret","deviceName":"Test Tablet"}""", body)
    }

    @Test
    fun a_pairing_that_cannot_be_stored_ends_the_offer_and_says_so() {
        offerFor()
        routes.on("/api/v1/pair") { routes.json(200, """{"deviceId":"d1","token":"issued-token"}""") }
        credentials.failSave = true
        vm.confirmPairing()
        awaitUntil(message = "a problem") { state.problem != null }
        assertEquals(uiText(R.string.error_pairing_not_saved), state.problem)
        assertNull(state.offer)
        assertNull(state.paired)
        assertNull(credentials.stored)
    }

    // ---- the live connection ----

    @Test
    fun pairing_again_while_connected_ends_the_old_connection_and_uses_the_new_token() {
        streamAnswers({ upgrade { it.send(hello()) } })
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        offerFor()
        routes.on("/api/v1/pair") { routes.json(200, """{"deviceId":"d2","token":"new-token"}""") }
        vm.confirmPairing()
        awaitUntil(message = "a second stream") { streamRequests() == 2 }
        awaitUntil(message = "connected again") { state.live.link == LinkState.CONNECTED }
        assertEquals("Bearer new-token", routes.requests.last { it.url.encodedPath == "/api/v1/stream" }.headers["Authorization"])
    }

    @Test
    fun without_a_paired_pc_allowing_the_network_starts_nothing() {
        vm.setLocalNetworkAllowed(true)
        assertEquals(0, routes.requests.size)
        assertEquals(LinkState.CONNECTING, state.live.link)
    }

    @Test
    fun a_hello_makes_the_link_connected_and_the_stream_carries_the_token() {
        streamAnswers({ upgrade { it.send(hello()) } })
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        assertEquals("Bearer $token", routes.requests.first { it.url.encodedPath == "/api/v1/stream" }.headers["Authorization"])
        assertNull(state.live.route)
        assertNull(state.live.snapshot)
        assertEquals(Freshness.OFFLINE, state.live.freshness)
    }

    @Test
    fun a_snapshot_is_published_with_its_freshness() {
        streamAnswers({ upgrade { it.send(hello()); it.send(snapshot(5)) } })
        connect()
        awaitUntil(message = "a snapshot") { state.live.snapshot != null }
        assertEquals(5L, requireNotNull(state.live.snapshot).sequence)
        assertEquals(Freshness.LIVE, state.live.freshness)
    }

    @Test
    fun a_route_event_is_kept_and_clears_an_earlier_route_problem() {
        streamAnswers({ upgrade { it.send(hello()); it.send("""{"type":"navigation.route","revision":4,"status":"idle"}""") } })
        connect()
        awaitUntil(message = "a route") { state.live.route != null }
        assertEquals(4L, requireNotNull(state.live.route).revision)
        assertNull(state.live.routeProblem)
    }

    @Test
    fun status_bye_and_unknown_events_change_nothing_visible() {
        streamAnswers({ upgrade {
            it.send(hello())
            it.send("""{"type":"game.status","status":"driving","game":"ets2","sessionId":"s"}""")
            it.send("""{"type":"future.thing"}""")
            it.send("""{"type":"bye","reason":"x"}""")
        } })
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        Thread.sleep(200)
        assertNull(state.live.snapshot)
        assertNull(state.live.route)
    }

    @Test
    fun when_the_stream_ends_the_link_waits_to_retry_and_reconnects_after_exactly_one_second() {
        streamAnswers(
            { upgrade { it.send(hello()); it.close(1000, null) } },
            { upgrade { it.send(hello()) } },
        )
        connect()
        awaitUntil(message = "waiting") { state.live.link == LinkState.WAITING_TO_RETRY }
        assertEquals(1, streamRequests())
        scheduler.advanceTimeBy(999)
        scheduler.runCurrent()
        assertEquals(LinkState.WAITING_TO_RETRY, state.live.link)
        assertEquals(1, streamRequests())
        scheduler.advanceTimeBy(1)
        scheduler.runCurrent()
        awaitUntil(message = "connected again") { state.live.link == LinkState.CONNECTED && streamRequests() == 2 }
    }

    @Test
    fun a_new_connection_forgets_the_route_of_the_old_one() {
        streamAnswers(
            { upgrade { it.send(hello()); it.send("""{"type":"navigation.route","revision":4,"status":"idle"}"""); it.close(1000, null) } },
            { upgrade { it.send(hello()) } },
        )
        connect()
        awaitUntil(message = "a route") { state.live.route != null }
        awaitUntil(message = "waiting") { state.live.link == LinkState.WAITING_TO_RETRY }
        assertNotNull("the old route stays while waiting", state.live.route)
        scheduler.advanceTimeBy(1_000)
        scheduler.runCurrent()
        awaitUntil(message = "route cleared by the new hello") { state.live.route == null && state.live.link == LinkState.CONNECTED }
    }

    @Test
    fun a_401_means_the_device_must_be_paired_again_and_there_is_no_retry() {
        streamAnswers({ routes.json(401, """{"code":"unauthorized"}""") })
        connect()
        awaitUntil(message = "needs repair") { state.live.link == LinkState.NEEDS_REPAIR }
        scheduler.advanceTimeBy(60_000)
        scheduler.runCurrent()
        assertEquals(1, streamRequests())
        assertEquals(LinkState.NEEDS_REPAIR, state.live.link)
    }

    @Test
    fun another_key_at_the_address_is_an_identity_change_and_there_is_no_retry() {
        streamAnswers({ upgrade { it.send(hello()) } })
        connect(paired(pin = pc.wrongPin))
        awaitUntil(message = "identity changed") { state.live.link == LinkState.IDENTITY_CHANGED }
        scheduler.advanceTimeBy(60_000)
        scheduler.runCurrent()
        assertEquals("the server never saw a request", 0, routes.requests.size)
        assertEquals(LinkState.IDENTITY_CHANGED, state.live.link)
    }

    @Test
    fun a_pc_that_does_not_answer_is_waiting_to_retry_and_other_errors_count_as_unreachable() {
        streamAnswers({ routes.json(503, """{"code":"internal_error"}""") })
        connect()
        awaitUntil(message = "waiting") { state.live.link == LinkState.WAITING_TO_RETRY }
        assertEquals(1, streamRequests())
    }

    @Test
    fun a_failed_round_asks_the_network_once_and_an_answer_that_is_not_private_is_ignored() {
        finder.found = listOf(DiscoveredServer("My PC", serverId, "8.8.8.8", 7443))
        streamAnswers({ routes.json(503, """{"code":"internal_error"}""") })
        connect()
        awaitUntil(message = "waiting") { state.live.link == LinkState.WAITING_TO_RETRY }
        assertEquals(1, finder.asked)
        assertEquals("no second attempt at the announced address", 1, streamRequests())
    }

    @Test
    fun the_wait_doubles_up_to_fifteen_seconds_while_the_pc_stays_away() {
        streamAnswers({ routes.json(503, """{"code":"internal_error"}""") })
        connect()
        awaitUntil(message = "first wait") { state.live.link == LinkState.WAITING_TO_RETRY }
        var expected = 1
        for (wait in listOf(1_000L, 2_000L, 4_000L, 8_000L, 15_000L, 15_000L)) {
            scheduler.advanceTimeBy(wait - 1)
            scheduler.runCurrent()
            Thread.sleep(50)
            assertEquals("no attempt before ${wait}ms", expected, streamRequests())
            scheduler.advanceTimeBy(1)
            scheduler.runCurrent()
            expected++
            awaitUntil(message = "attempt $expected") { streamRequests() == expected && state.live.link == LinkState.WAITING_TO_RETRY }
        }
    }

    @Test
    fun allowing_the_network_twice_does_not_start_a_second_connection() {
        streamAnswers({ upgrade { it.send(hello()) } })
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        vm.setLocalNetworkAllowed(true)
        Thread.sleep(200)
        assertEquals(1, streamRequests())
    }

    @Test
    fun withdrawing_the_permission_stops_the_connection_and_says_that_the_network_is_blocked() {
        streamAnswers({ upgrade { it.send(hello()) } })
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        assertFalse(state.live.networkBlocked)
        vm.setLocalNetworkAllowed(false)
        assertEquals(LinkState.CONNECTED, state.live.link)
        assertTrue(state.live.networkBlocked)
        // Nothing can be asked of the PC any more.
        vm.setDestination(1.0, 2.0)
        Thread.sleep(200)
        assertTrue(routes.requests.none { it.url.encodedPath == "/api/v1/navigation/destination" })
    }

    // ---- asking the PC to lead somewhere ----

    @Test
    fun without_a_connection_a_destination_request_is_silently_ignored() {
        vm.setDestination(1.0, 2.0)
        vm.clearDestination()
        assertEquals(0, routes.requests.size)
        assertNull(state.live.routeProblem)
    }

    @Test
    fun a_button_is_pressed_and_let_go_even_when_the_finger_is_gone_at_once() {
        val heard = java.util.concurrent.LinkedBlockingQueue<String>()
        streamAnswers({
            MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    webSocket.send(hello())
                    webSocket.send("""{"type":"controls.status","state":"ready"}""")
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    heard += text
                }
            }).build()
        })
        vm.pressButton(BoxButton.HORN, true) // without a connection nothing happens
        connect()
        awaitUntil(message = "ready") { state.live.connection.controls == ControlsState.READY }
        vm.pressButton(BoxButton.HORN, true)
        vm.pressButton(BoxButton.HORN, false)
        awaitUntil(message = "both") { heard.size == 2 }
        assertEquals(
            listOf("press", "release").map { """{"type":"controls.input","button":"horn","action":"$it"}""" },
            heard.toList(),
        )
    }

    @Test
    fun a_destination_is_sent_with_the_token_and_cleared_with_a_delete() {
        streamAnswers({ upgrade { it.send(hello()) } })
        routes.on("/api/v1/navigation/destination") { MockResponse.Builder().code(204).build() }
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        vm.setDestination(10.5, -20.0)
        awaitUntil(message = "put") { routes.requests.any { it.method == "PUT" } }
        val put = routes.requests.first { it.method == "PUT" }
        assertEquals("""{"x":10.5,"z":-20.0}""", put.body?.utf8())
        assertEquals("Bearer $token", put.headers["Authorization"])
        vm.clearDestination()
        awaitUntil(message = "delete") { routes.requests.any { it.method == "DELETE" } }
        assertNull(state.live.routeProblem)
    }

    @Test
    fun a_navigation_mode_is_sent_and_a_refused_one_is_told_apart_from_a_route_problem() {
        streamAnswers({ upgrade { it.send(hello()) } })
        var answer = 400
        routes.on("/api/v1/navigation/mode") {
            if (answer == 204) MockResponse.Builder().code(204).build() else routes.json(answer, """{"code":"bad_request"}""")
        }
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        vm.setNavigationMode(NavigationMode.SMALL_ROADS)
        awaitUntil(message = "a mode problem") { state.live.modeProblem != null }
        assertEquals("""{"mode":"small_roads"}""", routes.requests.first { it.method == "PUT" }.body?.utf8())
        assertEquals(uiText(R.string.error_refused, 400), state.live.modeProblem)
        assertNull(state.live.routeProblem)
        answer = 204
        vm.setNavigationMode(NavigationMode.SHORTEST)
        awaitUntil(message = "the problem cleared") { state.live.modeProblem == null }
    }

    @Test
    fun the_answer_about_the_games_checkpoints_says_how_many_and_how_old() {
        streamAnswers({ upgrade { it.send(hello()) } })
        var answer = """{"code":"not_found"}"""
        routes.on("/api/v1/navigation/checkpoints") { routes.json(if ("code" in answer) 404 else 200, answer) }
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        fun ask(json: String): CheckpointsAnswer {
            answer = json
            return kotlinx.coroutines.runBlocking { vm.leadByCheckpoints() }
        }
        fun found(savedAgoS: Int, taken: Int, offMap: Int, leftOut: Int) = ask("""{"savedAgoS":$savedAgoS,"taken":$taken,"offMap":$offMap,"leftOut":$leftOut}""")
        assertEquals(CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_unreadable)), ask(answer))
        assertEquals("POST", routes.requests.last().method)
        assertEquals(CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_off)), ask("""{"code":"checkpoints_off"}"""))
        val minute = uiText(R.string.nav_time_min, 1L)
        assertEquals(CheckpointsAnswer.Led(uiText(R.string.nav_checkpoints_all, 2, minute), all = true), found(5, 2, 0, 0))
        val hours = uiText(R.string.nav_time_h_min, 2L, 5L)
        assertEquals(CheckpointsAnswer.Led(uiText(R.string.nav_checkpoints_some, 4, 7, hours), all = false), found(7_530, 4, 1, 2))
        assertEquals(CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_none, minute)), found(60, 0, 0, 0))
        assertEquals(CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_off_map, minute)), found(60, 0, 1, 0))
    }

    @Test
    fun a_stop_is_sent_and_one_too_many_says_how_many_there_can_be() {
        streamAnswers({ upgrade { it.send(hello()) } })
        var answer = 204
        routes.on("/api/v1/navigation/via") {
            if (answer == 204) MockResponse.Builder().code(204).build() else routes.json(answer, "{\"code\":\"too_many_vias\"}")
        }
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        vm.addStop(10.5, -20.0, null, StopKind.REST)
        awaitUntil(message = "post") { routes.requests.any { it.url.encodedPath == "/api/v1/navigation/via" } }
        val post = routes.requests.first { it.url.encodedPath == "/api/v1/navigation/via" }
        assertEquals("{\"x\":10.5,\"z\":-20.0,\"kind\":\"rest\"}", post.body?.utf8())
        answer = 409
        vm.addStop(1.0, 2.0, "Lyon", null)
        awaitUntil(message = "a route problem") { state.live.routeProblem != null }
        assertEquals(uiText(R.string.nav_stops_full, 3), state.live.routeProblem)
    }

    @Test
    fun a_refused_destination_leaves_a_route_problem_that_the_next_request_clears() {
        streamAnswers({ upgrade { it.send(hello()) } })
        var answer = 400
        routes.on("/api/v1/navigation/destination") {
            if (answer == 204) MockResponse.Builder().code(204).build() else routes.json(answer, """{"code":"bad_request"}""")
        }
        connect()
        awaitUntil(message = "connected") { state.live.link == LinkState.CONNECTED }
        vm.setDestination(0.0, 0.0)
        awaitUntil(message = "a route problem") { state.live.routeProblem != null }
        assertEquals(uiText(R.string.error_refused, 400), state.live.routeProblem)
        answer = 204
        vm.setDestination(0.0, 0.0)
        awaitUntil(message = "the problem cleared") { state.live.routeProblem == null }
    }
}
