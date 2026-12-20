package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.presentation.noticeFor

class MapNoticeTest {
    private val manifest = manifestFor(ByteArray(64) { it.toByte() }).copy(mapId = "blake3:one", sourceMapId = "source-one")
    private val marker = LiveMarker(lon = 6.0, lat = 51.0, bearingDegrees = 90.0)

    private fun snapshot(
        status: GameStatus = GameStatus.DRIVING,
        source: String? = "source-one",
        game: GameKind = GameKind.ETS2,
    ) = TelemetrySnapshot(
        schemaVersion = 1, sessionId = "s", sequence = 1, timestampMs = 1, gameStatus = status, game = game,
        vehicle = Vehicle(speedMps = 10f), navigation = Navigation(), sourceMapId = source,
    )

    @Test
    fun no_snapshot_or_no_map_identity_is_an_unknown_map_and_a_driving_game_gets_its_own_notice() {
        assertEquals(MapNotice.UNKNOWN_MAP, manifest.noticeFor(null, live = true, marker = null))
        assertEquals(MapNotice.UNKNOWN_MAP, manifest.noticeFor(snapshot(GameStatus.DISCONNECTED, null), true, null))
        assertEquals(MapNotice.UNKNOWN_MAP_WHILE_DRIVING, manifest.noticeFor(snapshot(GameStatus.DRIVING, null), true, null))
        assertEquals(MapNotice.UNKNOWN_MAP_WHILE_DRIVING, manifest.noticeFor(snapshot(GameStatus.PAUSED, null), true, null))
    }

    @Test
    fun a_different_map_is_a_mismatch_even_when_nothing_is_live() {
        assertEquals(MapNotice.MISMATCH, manifest.noticeFor(snapshot(source = "source-two"), live = false, marker = null))
    }

    @Test
    fun the_right_map_waits_for_a_fresh_position_then_checks_the_extent() {
        assertEquals(MapNotice.WAITING, manifest.noticeFor(snapshot(), live = false, marker = null))
        assertEquals(MapNotice.OUTSIDE, manifest.noticeFor(snapshot(), live = true, marker = null))
        assertEquals(MapNotice.NONE, manifest.noticeFor(snapshot(), live = true, marker = marker))
    }
}
