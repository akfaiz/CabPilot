package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.VectorManifest

/** Why the truck is not on the map, if it is not. The words belong to the UI; the rule is here so it is tested. */
enum class MapNotice {
    /** The truck is drawn. */
    NONE,

    /** The game's map is not known. */
    UNKNOWN_MAP,

    /** As [UNKNOWN_MAP], while the game is driving: the PC app can say why. */
    UNKNOWN_MAP_WHILE_DRIVING,

    /** The game's map is not the one that is open, or the package is unverified. */
    MISMATCH,

    /** The right map, but there is no fresh position yet. */
    WAITING,

    /** The position is outside the map or invalid. */
    OUTSIDE,
}

/**
 * The reason for the state of the marker. [live] is a connected PC with fresh data; [marker] is
 * [VectorManifest.liveMarker] for the same snapshot. The order matters: identity before freshness before extent.
 */
fun VectorManifest.noticeFor(snapshot: TelemetrySnapshot?, live: Boolean, marker: LiveMarker?): MapNotice = when {
    snapshot == null || snapshot.sourceMapId == null ->
        if (snapshot?.gameStatus == GameStatus.DRIVING || snapshot?.gameStatus == GameStatus.PAUSED) {
            MapNotice.UNKNOWN_MAP_WHILE_DRIVING
        } else {
            MapNotice.UNKNOWN_MAP
        }
    !matchesMap(snapshot) -> MapNotice.MISMATCH
    !live -> MapNotice.WAITING
    marker == null -> MapNotice.OUTSIDE
    else -> MapNotice.NONE
}
