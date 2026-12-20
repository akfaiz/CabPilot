package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.TelemetryTracker
import com.akfaiz.cabpilot.core.domain.Vehicle

class TelemetryTrackerTest {
    private var now = 10_000L
    private val tracker = TelemetryTracker({ now })

    private fun snap(
        session: String = "s1",
        sequence: Long,
        status: GameStatus = GameStatus.DRIVING,
        serverTime: Long = 1_700_000_000_000,
        speed: Float? = 20f,
    ) = TelemetrySnapshot(
        schemaVersion = 1, sessionId = session, sequence = sequence, timestampMs = serverTime,
        gameStatus = status, game = GameKind.ETS2, vehicle = Vehicle(speedMps = speed), navigation = Navigation(),
    )

    @Test
    fun nothing_received_is_offline() {
        assertEquals(Freshness.OFFLINE, tracker.freshness())
        assertNull(tracker.snapshot)
    }

    @Test
    fun frames_keep_it_live_and_silence_makes_it_stale_without_inventing_values() {
        assertTrue(tracker.accept(snap(sequence = 1)))
        assertEquals(Freshness.LIVE, tracker.freshness())
        now += 900
        assertEquals(Freshness.LIVE, tracker.freshness())
        now += 200
        assertEquals(Freshness.STALE, tracker.freshness())
        // The last real value is still the one shown: no extrapolation.
        assertEquals(20f, tracker.snapshot?.vehicle?.speedMps)
        assertTrue(tracker.accept(snap(sequence = 2)))
        assertEquals(Freshness.LIVE, tracker.freshness())
    }

    @Test
    fun staleness_uses_our_clock_not_the_servers_timestamp() {
        // A server clock hours away from ours must not matter.
        tracker.accept(snap(sequence = 1, serverTime = 1))
        assertEquals(Freshness.LIVE, tracker.freshness())
        tracker.accept(snap(sequence = 2, serverTime = 4_000_000_000_000))
        assertEquals(Freshness.LIVE, tracker.freshness())
    }

    @Test
    fun a_sequence_going_backwards_in_a_session_is_dropped() {
        tracker.accept(snap(sequence = 10))
        assertFalse(tracker.accept(snap(sequence = 9, speed = 99f)))
        assertEquals(10, tracker.snapshot?.sequence)
        assertEquals(20f, tracker.snapshot?.vehicle?.speedMps)
    }

    @Test
    fun the_same_sequence_is_accepted_so_a_stale_notice_can_follow_the_last_frame() {
        tracker.accept(snap(sequence = 10))
        assertTrue(tracker.accept(snap(sequence = 10, status = GameStatus.STALE)))
        assertEquals(Freshness.STALE, tracker.freshness())
    }

    @Test
    fun a_new_session_restarts_the_sequence() {
        tracker.accept(snap(session = "s1", sequence = 5000))
        assertTrue(tracker.accept(snap(session = "s2", sequence = 1)))
        assertEquals("s2", tracker.snapshot?.sessionId)
        assertFalse(tracker.accept(snap(session = "s2", sequence = 0)))
    }

    @Test
    fun a_disconnected_game_is_offline_even_though_frames_arrive() {
        tracker.accept(snap(session = "none", sequence = 0, status = GameStatus.DISCONNECTED, speed = null))
        assertEquals(Freshness.OFFLINE, tracker.freshness())
        assertTrue(tracker.accept(snap(session = "s1", sequence = 4)))
        assertEquals(Freshness.LIVE, tracker.freshness())
    }

    @Test
    fun paused_with_frames_is_live() {
        tracker.accept(snap(sequence = 1, status = GameStatus.PAUSED, speed = 0f))
        assertEquals(Freshness.LIVE, tracker.freshness())
    }

    @Test
    fun a_new_connection_accepts_a_restarted_servers_lower_sequence_in_the_same_session() {
        tracker.accept(snap(session = "s1", sequence = 7000))
        // Without this, a restarted PC that counts from the start again would stay dropped forever.
        tracker.beginConnection()
        now += 3000
        assertEquals(Freshness.STALE, tracker.freshness())
        assertEquals(7000, tracker.snapshot?.sequence, "the old values stay visible, marked stale")
        assertTrue(tracker.accept(snap(session = "s1", sequence = 3, speed = 5f)))
        assertEquals(Freshness.LIVE, tracker.freshness())
        assertEquals(5f, tracker.snapshot?.vehicle?.speedMps)
        // And the ordering rule applies again within the new connection.
        assertFalse(tracker.accept(snap(session = "s1", sequence = 2)))
    }

    @Test
    fun reset_forgets_the_last_server() {
        tracker.accept(snap(sequence = 1))
        tracker.reset()
        assertEquals(Freshness.OFFLINE, tracker.freshness())
        assertNull(tracker.snapshot)
        assertTrue(tracker.accept(snap(sequence = 1)))
    }
}
