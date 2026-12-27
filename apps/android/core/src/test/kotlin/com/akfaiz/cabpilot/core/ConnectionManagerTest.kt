package com.akfaiz.cabpilot.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.ReceiveChannel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.consumeAsFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.ControlsInput
import com.akfaiz.cabpilot.core.domain.ControlsState
import com.akfaiz.cabpilot.core.domain.Credential
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.domain.DiscoveredServer
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.GameStatusReport
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.domain.HostPort
import com.akfaiz.cabpilot.core.domain.LanApi
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LiveConnection
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.ServerInfo
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.Vehicle

/**
 * [ConnectionManager] on virtual time with a fake PC: no sockets, no Android. The reconnect rules
 * that the view-model tests only reach through a real server are checked here in milliseconds.
 *
 * Test data is made up.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectionManagerTest {
    private val paired = PairedServer("sid", "My PC", "192.168.1.5", 7443, "pin", "dev", "token")

    /** A [LanApi] whose only working call is the stream; [onStream] decides what each attempt does. */
    private class FakeApi(private val endpoint: ServerEndpoint, private val onStream: (ServerEndpoint) -> Flow<StreamEvent>) : LanApi {
        /** What the stream was given to send. */
        var outgoing: ReceiveChannel<ControlsInput>? = null

        override fun stream(token: String, outgoing: ReceiveChannel<ControlsInput>?): Flow<StreamEvent> {
            this.outgoing = outgoing
            return onStream(endpoint)
        }

        override suspend fun serverInfo(): ServerInfo = error("unused")
        override suspend fun pair(secret: String, deviceName: String): Credential = error("unused")
        override suspend fun refresh(token: String): Credential = error("unused")
        override suspend fun gameStatus(token: String): GameStatusReport = error("unused")
        override suspend fun snapshot(token: String): TelemetrySnapshot = error("unused")
        override suspend fun route(token: String): RouteUpdate = error("unused")
        override suspend fun setDestination(token: String, x: Double, z: Double, label: String?) = error("unused")
        override suspend fun setNavigationMode(token: String, mode: com.akfaiz.cabpilot.core.domain.NavigationMode) = error("unused")
        override suspend fun searchPlaces(token: String, query: String) = error("unused")
        override suspend fun clearDestination(token: String) = error("unused")
        override suspend fun addVia(token: String, via: com.akfaiz.cabpilot.core.domain.AddVia) = error("unused")
        override suspend fun removeVia(token: String, id: Long) = error("unused")
        override suspend fun leadByCheckpoints(token: String) = error("unused")
        override suspend fun nearbyStops(token: String, kind: com.akfaiz.cabpilot.core.domain.StopKind) = error("unused")
        override suspend fun whereIs(token: String, x: Double, z: Double) = error("unused")
        override suspend fun wayTo(token: String, x: Double, z: Double) = error("unused")
        override suspend fun maps(token: String): List<AvailableMap> = error("unused")
        override suspend fun mapManifest(token: String, id: String): VectorManifest = error("unused")
        override suspend fun downloadMap(token: String, manifest: VectorManifest, directory: File, progress: (Long, Long) -> Unit): File =
            error("unused")
    }

    private class Harness(scope: TestScope, onStream: (ServerEndpoint) -> Flow<StreamEvent>, found: List<DiscoveredServer> = emptyList()) {
        val attempts = mutableListOf<ServerEndpoint>()
        val apis = mutableListOf<FakeApi>()
        var asked = 0
        val moved = mutableListOf<HostPort>()
        var routes = 0
        val manager = ConnectionManager(
            lan = { endpoint ->
                attempts += endpoint
                FakeApi(endpoint, onStream).also { apis += it }
            },
            finder = { _, _ ->
                asked++
                found
            },
            clockMs = { scope.currentTime },
        )
    }

    private fun TestScope.harness(found: List<DiscoveredServer> = emptyList(), onStream: (ServerEndpoint) -> Flow<StreamEvent>) =
        Harness(this, onStream, found)

    private fun Harness.start(scope: TestScope, server: PairedServer = paired) =
        manager.start(scope.backgroundScope, server, onMoved = { moved += it }, onRoute = { routes++ })

    private fun hello(guidance: Boolean) = StreamEvent.Hello(1, "sid", "dev", guidance)

    private fun hello() = StreamEvent.Hello(1, "sid", "dev")

    private fun snapshot(sequence: Long) = TelemetrySnapshot(
        1, "s", sequence, 0, GameStatus.DRIVING, GameKind.ETS2, Vehicle(), null, Navigation(),
    )

    private fun route(revision: Long) = RouteUpdate(revision, RouteStatus.IDLE)

    private val unreachable = LanException.Unreachable(RuntimeException("no route to host"))

    @Test
    fun a_pc_that_serves_too_many_devices_is_said_to_be_busy() = runTest {
        val h = harness { flow { throw LanException.Api(503, ErrorCode.TOO_MANY_CONNECTIONS) } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.WAITING_TO_RETRY, h.manager.state.value.link)
        assertTrue(h.manager.state.value.pcBusy)
    }

    @Test
    fun a_hello_connects_and_a_snapshot_is_live_until_it_is_a_second_old() = runTest {
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); emit(StreamEvent.Snapshot(snapshot(1))); open.await() } }
        assertNull(h.manager.activeLink())
        h.start(this)
        runCurrent()
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        assertEquals(1L, h.manager.state.value.snapshot?.sequence)
        assertTrue(h.manager.state.value.isFresh)
        assertNotNull(h.manager.activeLink())
        advanceTimeBy(1_300)
        assertEquals(Freshness.STALE, h.manager.state.value.freshness)
        assertTrue(!h.manager.state.value.isFresh)
    }

    @Test
    fun a_stream_that_ends_waits_one_second_and_connects_again() = runTest {
        var round = 0
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); if (++round > 1) open.await() } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.WAITING_TO_RETRY, h.manager.state.value.link)
        assertNull(h.manager.activeLink(), "no connection to ask things of")
        advanceTimeBy(999)
        assertEquals(1, h.attempts.size)
        advanceTimeBy(1)
        runCurrent()
        assertEquals(2, h.attempts.size)
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
    }

    @Test
    fun the_wait_doubles_while_the_pc_stays_away_and_stops_growing_at_fifteen_seconds() = runTest {
        val h = harness { flow { throw unreachable } }
        fun after(ms: Long) {
            advanceTimeBy(ms)
            runCurrent()
        }
        h.start(this)
        runCurrent()
        assertEquals(1, h.attempts.size)
        // Attempts begin at 0, 1 s, 3 s, 7 s, 15 s, 30 s, 45 s: waits of 1, 2, 4, 8, 15, 15 seconds.
        var expected = 1
        for (wait in listOf(1_000L, 2_000L, 4_000L, 8_000L, 15_000L, 15_000L)) {
            after(wait - 1)
            assertEquals(expected, h.attempts.size, "one millisecond before the $wait ms wait ends")
            after(1)
            expected++
            assertEquals(expected, h.attempts.size, "when the $wait ms wait ends")
        }
    }

    @Test
    fun a_pc_that_no_longer_knows_the_device_ends_the_loop_in_needs_repair() = runTest {
        val h = harness { flow { throw LanException.Api(401, "unauthorized") } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.NEEDS_REPAIR, h.manager.state.value.link)
        advanceTimeBy(120_000)
        assertEquals(1, h.attempts.size, "never retried")
        assertEquals(0, h.asked, "discovery is not asked when the PC answered")
    }

    @Test
    fun answers_with_another_key_everywhere_end_the_loop_as_identity_changed() = runTest {
        val h = harness { flow { throw LanException.PinMismatch(RuntimeException("different key")) } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.IDENTITY_CHANGED, h.manager.state.value.link)
        advanceTimeBy(120_000)
        assertEquals(1, h.attempts.size, "never retried")
    }

    @Test
    fun other_api_errors_count_as_unreachable_and_are_retried() = runTest {
        val h = harness { flow { throw LanException.Api(503, "internal_error") } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.WAITING_TO_RETRY, h.manager.state.value.link)
        advanceTimeBy(1_000)
        runCurrent()
        assertEquals(2, h.attempts.size)
    }

    @Test
    fun a_pc_that_moved_is_found_by_discovery_tried_at_once_and_its_address_is_reported_once() = runTest {
        val open = CompletableDeferred<Unit>()
        val announced = DiscoveredServer("My PC", "sid", "192.168.1.9", 7443)
        val h = harness(found = listOf(announced)) { endpoint ->
            flow {
                if (endpoint.host != "192.168.1.9") throw unreachable
                emit(hello())
                open.await()
            }
        }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        assertEquals(listOf("192.168.1.5", "192.168.1.9"), h.attempts.map { it.host })
        assertEquals(1, h.asked)
        assertEquals(listOf(HostPort("192.168.1.9", 7443)), h.moved)
    }

    @Test
    fun an_announcement_on_a_public_address_or_for_another_pc_is_ignored() = runTest {
        val found = listOf(
            DiscoveredServer("My PC", "sid", "8.8.8.8", 7443),
            DiscoveredServer("Other", "other", "192.168.1.9", 7443),
        )
        val h = harness(found) { flow { throw unreachable } }
        h.start(this)
        runCurrent()
        assertEquals(1, h.asked)
        assertEquals(1, h.attempts.size)
        assertTrue(h.moved.isEmpty())
    }

    @Test
    fun a_discovery_that_fails_is_the_same_as_finding_nothing() = runTest {
        val manager = ConnectionManager(
            lan = { endpoint -> FakeApi(endpoint) { flow { throw unreachable } } },
            finder = { _, _ -> error("no network service") },
            clockMs = { currentTime },
        )
        manager.start(backgroundScope, paired, {}, {})
        runCurrent()
        assertEquals(LinkState.WAITING_TO_RETRY, manager.state.value.link)
    }

    @Test
    fun a_route_replaces_the_old_one_tells_the_caller_and_a_new_connection_forgets_it() = runTest {
        var round = 0
        val open = CompletableDeferred<Unit>()
        val h = harness {
            flow {
                emit(hello())
                if (++round == 1) {
                    emit(StreamEvent.Route(route(4)))
                } else {
                    open.await()
                }
            }
        }
        h.start(this)
        runCurrent()
        assertEquals(4L, h.manager.state.value.route?.revision)
        assertEquals(1, h.routes)
        advanceTimeBy(1_000)
        runCurrent()
        assertNull(h.manager.state.value.route, "the new hello cleared the route")
    }

    /** A snapshot in which the announcements with these numbers hold. */
    private fun saying(sequence: Long, vararg cues: Long) = StreamEvent.Snapshot(
        snapshot(sequence).copy(guidance = Guidance(1, Turn.LEFT, distanceM = 300f, cues = cues.map { Cue(it, Turn.LEFT) })),
    )

    @Test
    fun announcements_made_before_the_connection_are_not_among_those_to_say() = runTest {
        val events = Channel<StreamEvent>(Channel.UNLIMITED)
        val h = harness { events.consumeAsFlow() }
        h.start(this)
        fun cuesAfter(event: StreamEvent): List<Long> {
            events.trySend(event)
            runCurrent()
            return h.manager.state.value.cues.map { it.sequence }
        }
        cuesAfter(hello())
        assertEquals(emptyList(), cuesAfter(saying(1, 6, 7)))
        val first = cuesAfter(saying(2, 7, 8)).single()
        // It holds on, and is still the same one; a snapshot out of order changes nothing.
        assertEquals(listOf(first), cuesAfter(saying(3, 8)))
        assertEquals(listOf(first), cuesAfter(saying(2)))
        assertEquals(listOf(first, first + 1), cuesAfter(saying(4, 8, 9)))
        assertEquals(emptyList(), cuesAfter(StreamEvent.Snapshot(snapshot(5))))
        // Nothing was said when the last one held, so this one is new.
        assertEquals(listOf(first + 2), cuesAfter(saying(6, 10)))
    }

    @Test
    fun a_pc_that_restarted_and_counts_from_the_start_is_heard_again() = runTest {
        val connections = listOf(listOf(saying(50), saying(51, 40)), listOf(saying(1), saying(2, 1)))
        var attempt = 0
        val h = harness {
            flow {
                val now = connections[attempt++]
                emit(hello())
                now.forEach { emit(it) }
                if (attempt == connections.size) awaitCancellation()
            }
        }
        h.start(this)
        runCurrent()
        val before = h.manager.state.value.cues.single().sequence
        advanceTimeBy(1_000)
        runCurrent()
        assertEquals(2, attempt)
        assertTrue(h.manager.state.value.cues.single().sequence > before)
    }

    @Test
    fun an_unknown_or_status_event_changes_nothing() = runTest {
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); emit(StreamEvent.Unknown("future")); emit(StreamEvent.Bye("bye")); open.await() } }
        h.start(this)
        runCurrent()
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        assertNull(h.manager.state.value.snapshot)
    }

    @Test
    fun starting_twice_runs_one_loop() = runTest {
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); open.await() } }
        h.start(this)
        h.start(this)
        runCurrent()
        assertEquals(1, h.attempts.size)
    }

    @Test
    fun stopping_ends_the_loop_but_leaves_the_last_state_and_reset_clears_it() = runTest {
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); emit(StreamEvent.Snapshot(snapshot(7))); open.await() } }
        h.start(this)
        runCurrent()
        h.manager.stop()
        runCurrent()
        assertNull(h.manager.activeLink())
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        advanceTimeBy(60_000)
        assertEquals(1, h.attempts.size, "no further attempts")
        h.manager.reset()
        assertEquals(LiveConnection(), h.manager.state.value)
    }

    @Test
    fun a_socket_that_fails_because_it_was_stopped_changes_nothing() = runTest {
        // Stopping closes the socket, and its failure can arrive before the cancellation does.
        val h = harness {
            flow {
                emit(hello())
                try {
                    awaitCancellation()
                } finally {
                    throw unreachable
                }
            }
        }
        h.start(this)
        runCurrent()
        val before = h.manager.state.value
        h.manager.stop()
        runCurrent()
        assertEquals(before, h.manager.state.value)
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        assertEquals(0, h.asked, "a stopped loop does not look for the PC")
        assertEquals(1, h.attempts.size)
    }

    @Test
    fun a_stream_that_ends_because_it_was_stopped_changes_nothing() = runTest {
        val h = harness {
            flow {
                emit(hello())
                try {
                    awaitCancellation()
                } catch (_: CancellationException) {
                    // The close of the socket ended the stream first.
                }
            }
        }
        h.start(this)
        runCurrent()
        h.manager.stop()
        runCurrent()
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
    }

    @Test
    fun stopping_while_listening_for_the_pc_leaves_the_state_as_it_was() = runTest {
        val manager = ConnectionManager(
            lan = { endpoint -> FakeApi(endpoint) { flow { throw unreachable } } },
            finder = { _, _ -> awaitCancellation() },
            clockMs = { currentTime },
        )
        manager.start(backgroundScope, paired, {}, {})
        runCurrent()
        assertEquals(LinkState.CONNECTING, manager.state.value.link)
        manager.stop()
        runCurrent()
        assertEquals(LinkState.CONNECTING, manager.state.value.link)
    }

    /** A PC that gives out "token-2", "token-3"… and notes what each stream was opened with. */
    private class RenewingPc(private val scope: TestScope, private val onRefresh: () -> Unit = {}) {
        val streamed = mutableListOf<String>()
        var issued = 1
        val manager = ConnectionManager(
            lan = { endpoint ->
                val api = FakeApi(endpoint) { flow { emit(StreamEvent.Hello(1, "sid", "dev")) } }
                object : LanApi by api {
                    override suspend fun refresh(token: String): Credential {
                        onRefresh()
                        return Credential("dev", "token-${++issued}")
                    }

                    override fun stream(token: String, outgoing: ReceiveChannel<ControlsInput>?): Flow<StreamEvent> {
                        streamed += token
                        return api.stream(token, outgoing)
                    }
                }
            },
            finder = { _, _ -> emptyList() },
            clockMs = { scope.currentTime },
        )
    }

    @Test
    fun the_token_is_replaced_once_and_stored_before_it_is_used() = runTest {
        val pc = RenewingPc(this)
        val kept = mutableListOf<String>()
        pc.manager.start(backgroundScope, paired, {}, {}, keepToken = { assertTrue(pc.streamed.isEmpty()); kept.add(it) })
        advanceTimeBy(1_500)
        runCurrent()
        assertEquals(listOf("token-2"), kept)
        assertEquals(listOf("token-2", "token-2"), pc.streamed, "the next connection keeps the new one")
    }

    @Test
    fun a_token_that_cannot_be_stored_is_not_used_and_is_asked_for_again() = runTest {
        val pc = RenewingPc(this)
        pc.manager.start(backgroundScope, paired, {}, {}, keepToken = { false })
        advanceTimeBy(1_500)
        runCurrent()
        assertEquals(listOf("token", "token"), pc.streamed)
        assertEquals(3, pc.issued)
    }

    @Test
    fun a_pc_that_refuses_to_replace_the_token_is_still_listened_to() = runTest {
        val pc = RenewingPc(this) { throw LanException.Api(404, ErrorCode.NOT_FOUND) }
        pc.manager.start(backgroundScope, paired, {}, {}, keepToken = { error("nothing to keep") })
        runCurrent()
        assertEquals(listOf("token"), pc.streamed)
    }

    @Test
    fun a_pc_that_cannot_be_reached_for_a_new_token_is_tried_again() = runTest {
        var away = true
        val pc = RenewingPc(this) { if (away) throw unreachable }
        val kept = mutableListOf<String>()
        pc.manager.start(backgroundScope, paired, {}, {}, keepToken = { kept.add(it) })
        runCurrent()
        assertEquals(emptyList(), pc.streamed)
        assertEquals(LinkState.WAITING_TO_RETRY, pc.manager.state.value.link)
        away = false
        advanceTimeBy(1_000)
        runCurrent()
        assertEquals(listOf("token-2"), pc.streamed)
        assertEquals(listOf("token-2"), kept)
    }

    private fun FakeApi.sent(): List<String> =
        generateSequence { requireNotNull(outgoing).tryReceive().getOrNull() }.map { "${it.button} ${it.action}" }.toList()

    @Test
    fun a_held_button_is_pressed_once_told_of_while_it_is_held_and_let_go() = runTest {
        val h = harness { flow { emit(hello()); awaitCancellation() } }
        h.start(this)
        runCurrent()
        val finger = launch { requireNotNull(h.manager.activeLink()).hold(BoxButton.HORN) }
        advanceTimeBy(450)
        assertEquals(listOf("horn press", "horn hold", "horn hold"), h.apis.single().sent())
        finger.cancel()
        runCurrent()
        assertEquals(listOf("horn release"), h.apis.single().sent())
        advanceTimeBy(1_000)
        assertEquals(emptyList(), h.apis.single().sent())
    }

    @Test
    fun a_press_is_not_carried_over_to_the_next_connection() = runTest {
        val end = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); if (end.isCompleted) awaitCancellation() else end.await() } }
        h.start(this)
        runCurrent()
        val finger = launch { requireNotNull(h.manager.activeLink()).hold(BoxButton.HORN) }
        runCurrent()
        end.complete(Unit)
        advanceTimeBy(2_000)
        assertEquals(2, h.apis.size)
        finger.cancel()
        runCurrent()
        assertEquals(emptyList(), h.apis.last().sent())
    }

    @Test
    fun what_the_pc_says_of_the_buttons_is_kept_until_the_next_connection() = runTest {
        var told: ControlsState? = ControlsState.READY
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); told?.let { emit(StreamEvent.Controls(it)) }; if (told != null) open.await() else awaitCancellation() } }
        assertNull(h.manager.state.value.controls)
        h.start(this)
        runCurrent()
        assertEquals(ControlsState.READY, h.manager.state.value.controls)
        told = null
        open.complete(Unit)
        advanceTimeBy(1_500)
        assertEquals(LinkState.CONNECTED, h.manager.state.value.link)
        assertNull(h.manager.state.value.controls, "a PC without a button box says nothing")
    }

    @Test
    fun a_pc_that_does_not_say_it_guides_is_too_old_until_an_updated_one_answers() = runTest {
        var guides = false
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello(guides)); if (!guides) open.await() else awaitCancellation() } }
        assertNull(h.manager.state.value.guides, "nothing is known before the PC has greeted")
        h.start(this)
        runCurrent()
        assertEquals(false, h.manager.state.value.guides)
        guides = true
        open.complete(Unit)
        runCurrent()
        assertEquals(false, h.manager.state.value.guides, "the link is down: what was said last holds")
        advanceTimeBy(1_500)
        assertEquals(true, h.manager.state.value.guides)
    }

    @Test
    fun a_loop_can_start_again_after_it_was_stopped() = runTest {
        val open = CompletableDeferred<Unit>()
        val h = harness { flow { emit(hello()); open.await() } }
        h.start(this)
        runCurrent()
        h.manager.stop()
        runCurrent()
        h.start(this)
        runCurrent()
        assertEquals(2, h.attempts.size)
    }
}
