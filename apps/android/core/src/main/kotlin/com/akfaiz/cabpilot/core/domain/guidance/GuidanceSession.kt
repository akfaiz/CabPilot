package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import kotlin.math.max
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The next maneuver, as the driver should see it now. */
data class Guidance(
    /** The turn that is coming; null when what is coming is the arrival. */
    val turn: Turn?,
    /** For a roundabout, the exit to take (1 is the first), 0 when not known. */
    val exit: Int,
    /** Which maneuver of the route that is (0 first), and how many there are, the arrival included. */
    val maneuverIndex: Int,
    val maneuvers: Int,
    /** Meters along the route to it; 0 from a ferry's or train's terminal until the truck is over. */
    val distanceToManeuverM: Double,
    val remainingM: Double,
    val remainingS: Double,
    /** What to say now, with a key that changes with each new announcement. */
    val spoken: Spoken?,
    /** Meters along the route to the next traffic light, once it is near enough to say; null while none is. */
    val distanceToLightM: Double? = null,
)

/**
 * One announcement, as what it says and not as words: the words belong to the app, which has them in the
 * language of the device (and the voice that reads them).
 */
data class Spoken(
    val key: String,
    /** The turn announced; null for the arrival. */
    val turn: Turn?,
    /** For a roundabout, the exit to take (1 is the first), 0 when not known. */
    val exit: Int,
    /** "In this many meters"; null when the announcement says the maneuver plainly, without a distance. */
    val inMeters: Int?,
)

/**
 * Guides along the CabPilot route: works out the route's turns ([GuidanceRoute]), says where the
 * truck is along it and which maneuver is next. The PC still decides the route and reroutes when the truck
 * leaves it; this only guides along the route it sent, and says nothing while the truck is off it. Of a route with
 * stops on the way it guides to the first; once there, the PC sends the rest as a route of its own.
 *
 * Call it from one thread (the UI's); [state] is safe to read from anywhere.
 */
class GuidanceSession {
    private val _state = MutableStateFlow<Guidance?>(null)
    val state: StateFlow<Guidance?> = _state.asStateFlow()

    private var revision: Long? = null
    private var route: FollowedRoute? = null
    private var along: Double? = null
    private var announced: String? = null

    /** The route the PC sent, or none. A route already followed (same revision) is left alone. */
    fun setRoute(update: RouteUpdate?) {
        if (update == null || !update.isReady) {
            stop()
            return
        }
        if (route != null && revision == update.revision) return
        val built = GuidanceRoute.build(update.toFirstVia())
        if (built == null) {
            stop()
            return
        }
        revision = update.revision
        route = built
        along = null
        announced = null
        _state.value = null
    }

    /** The truck's pose. Call only for snapshots that are fresh and of the map this route was drawn on. */
    fun onSnapshot(snapshot: TelemetrySnapshot) {
        val followed = route ?: return
        val pose = snapshot.position ?: return
        if (!pose.x.isFinite() || !pose.z.isFinite()) return
        val at = followed.locate(pose.x, pose.z, along)
        if (at == null) {
            // Off the route: nothing to say until the PC sends another one (or the truck is back on it).
            _state.value = null
            return
        }
        along = at
        _state.value = guidanceOf(followed, at)
    }

    private fun stop() {
        route = null
        revision = null
        along = null
        announced = null
        _state.value = null
    }

    private fun guidanceOf(route: FollowedRoute, at: Double): Guidance {
        val list = route.maneuvers
        val index = list.indexOfFirst { it.doneM >= at - PASSED_M }.let { if (it < 0) list.lastIndex else it }
        val next = list[index]
        val toGo = max(0.0, next.atM - at)
        val gap = next.atM - (list.getOrNull(index - 1)?.endM ?: 0.0)
        val remaining = max(0.0, route.totalM - at)

        // What is said: at each distance that fits in the stretch, once; a short stretch gets one cue at its end.
        val cues = CUES_M.filter { gap > it }.ifEmpty { listOf(gap) }
        val cue = cues.filter { toGo <= it }.minOrNull()
        val key = cue?.let { "$revision/$index/${it.toInt()}" }
        val spoken = if (cue != null && key != null && key != announced) {
            announced = key
            Spoken(key, next.turn, next.exit, inMeters(cue, gap))
        } else {
            null
        }
        return Guidance(
            turn = next.turn,
            exit = next.exit,
            maneuverIndex = index,
            maneuvers = list.size,
            distanceToManeuverM = toGo,
            remainingM = remaining,
            remainingS = route.timeS * remaining / route.totalM,
            spoken = spoken,
            distanceToLightM = route.lightsM.firstOrNull { it >= at }?.let { it - at }?.takeIf { it <= LIGHT_AHEAD_M },
        )
    }

    /** The distance a cue names; the last cue of a stretch, and a stretch with no distance to name, name none. */
    private fun inMeters(cue: Double, gap: Double): Int? = if (cue >= gap || cue <= NEAR_M) null else cue.toInt()

    private companion object {
        /** Where the spoken cues come before a maneuver. */
        val CUES_M = listOf(800.0, 300.0, 80.0)
        const val NEAR_M = 80.0

        /** A maneuver is behind the truck once it is this far past it. */
        const val PASSED_M = 5.0

        /** A traffic light is told of from this far before it. */
        const val LIGHT_AHEAD_M = 500.0
    }
}
