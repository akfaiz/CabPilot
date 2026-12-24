package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.RouteLane
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import kotlin.math.hypot
import kotlin.math.max
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The next maneuver, as the driver should see it now. */
data class Guidance(
    /**
     * The turn that is coming; null when what is coming is the arrival. A crossing to go straight over, or a junction
     * where only the lane matters, takes its place while it is near.
     */
    val turn: Turn?,
    /** For a roundabout, the exit to take (1 is the first), 0 when not known. */
    val exit: Int,
    /**
     * Which maneuver of the route that is (0 first), and how many there are, the arrival included. A crossing to go
     * straight over is none of them: the maneuver is then the one after it.
     */
    val maneuverIndex: Int,
    val maneuvers: Int,
    /** Meters along the route to it, on a roundabout to its exit; 0 from a ferry's or train's terminal until the truck is over. */
    val distanceToManeuverM: Double,
    val remainingM: Double,
    val remainingS: Double,
    /** What to say now, with a key that changes with each new announcement. */
    val spoken: Spoken?,
    /** Meters along the route to the next traffic light, once it is near enough to say; null while none is. */
    val distanceToLightM: Double? = null,
    /** The lanes to choose from there, from left to right, once it is near enough; none when any will do or it is not known. */
    val lanes: List<RouteLane> = emptyList(),
    /** Which of their arrows shows the way through a roundabout; null for anything else, where [turn] says it. */
    val arrow: LaneWay? = null,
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
    /** The lanes to use, named in one announcement of each maneuver. */
    val lanes: LaneChoice? = null,
)

/**
 * Guides along the CabPilot route: works out the route's turns ([GuidanceRoute]), says where the
 * truck is along it and which maneuver is next. The PC still decides the route and reroutes when the truck
 * leaves it; this only guides along the route it sent, and says nothing while the truck is off it. A truck that has yet
 * to get to where the route begins, as in a yard, is not off it: it is guided there. Of a route with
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
    private var announcedStraight: String? = null

    /** What the keys of the announcements begin with: the revision the route first came as. */
    private var name: Long? = null

    /** The route while the truck has yet to get to it. */
    private var awaited: FollowedRoute? = null

    /** How far the truck was from where the route begins when it came, if it was not on it. */
    private var startGapM: Double? = null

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
        startGapM = null
        // The PC can work out the same route again before the truck is on it: what was said of it is not said twice.
        if (awaited?.isAs(built) != true) {
            name = update.revision
            announced = null
            announcedStraight = null
        }
        awaited = built
        _state.value = null
    }

    /** The truck's pose. Call only for snapshots that are fresh and of the map this route was drawn on. */
    fun onSnapshot(snapshot: TelemetrySnapshot) {
        val followed = route ?: return
        val pose = snapshot.position ?: return
        if (!pose.x.isFinite() || !pose.z.isFinite()) return
        if (awaited != null) {
            val toStart = toStartM(followed, pose.x, pose.z)
            if (toStart != null) {
                _state.value = guidanceOf(followed, -toStart)
                return
            }
        }
        val at = followed.locate(pose.x, pose.z, along)
        if (at == null) {
            // Off the route: nothing to say until the PC sends another one (or the truck is back on it).
            _state.value = null
            return
        }
        along = at
        _state.value = guidanceOf(followed, at)
    }

    /**
     * How far a truck still on its way to the route has to where it begins; null once it is on it, and when it goes
     * elsewhere. The nearest part of the route says nothing of that: from a yard it can be the road beyond the fence.
     */
    private fun toStartM(route: FollowedRoute, x: Double, z: Double): Double? {
        if (route.offM(x, z) <= REACHED_M) {
            awaited = null
            return null
        }
        val (startX, startZ) = route.pointAt(0.0)
        val toStart = hypot(x - startX, z - startZ)
        val gap = startGapM ?: toStart.takeIf { it <= START_REACH_M }?.also { startGapM = it } ?: return null
        return toStart.takeIf { it <= gap + ASTRAY_M }
    }

    private fun stop() {
        route = null
        revision = null
        along = null
        startGapM = null
        _state.value = null
    }

    /** What to show and say [at] meters along [route]; less than 0 for a truck that far from where it begins. */
    private fun guidanceOf(route: FollowedRoute, at: Double): Guidance {
        val list = route.maneuvers
        val index = list.indexOfFirst { it.doneM >= at - PASSED_M }.let { if (it < 0) list.lastIndex else it }
        val next = list[index]
        val toGo = max(0.0, next.atM - at)
        // Where the way to it began: the end of the maneuver before, or where the truck was when the route came.
        val from = list.getOrNull(index - 1)?.endM ?: -(startGapM ?: 0.0)
        val gap = next.atM - from
        val remaining = max(0.0, route.totalM - max(0.0, at))

        // What is said: at each distance that fits in the stretch, once; a short stretch gets one cue at its end.
        val cue = cueAt(CUES_M, toGo, gap)
        val key = cue?.let { "$name/$index/${it.toInt()}" }
        // The turns are announced as if there were no crossings on the way. Where both are due the crossing, which is
        // nearer, is said first and the turn with the next snapshot.
        val straight = route.straightsM.indexOfFirst { it >= at - PASSED_M }
            .takeIf { it >= 0 && route.straightsM[it] < next.atM && route.straightsM[it] - at <= STRAIGHT_AHEAD_M }
        val spoken = straight?.let { straightSpoken(route, it, at, from) }
            ?: if (cue != null && key != null && key != announced) {
                announced = key
                Spoken(key, next.turn, next.exit, inMeters(cue, gap), lanesAt(CUES_M, cue, gap, next.lanes))
            } else {
                null
            }
        // Of the crossings said and the places where only the lane matters the nearest is shown.
        val shown = route.straights.firstOrNull { it.doneM >= at - PASSED_M }?.takeIf { it.atM < next.atM && it.atM - at <= STRAIGHT_AHEAD_M }
        return Guidance(
            turn = if (shown != null) shown.turn else next.turn,
            exit = if (shown != null) 0 else next.exit,
            maneuverIndex = index,
            maneuvers = list.size,
            distanceToManeuverM = when {
                shown != null -> max(0.0, shown.atM - at)
                next.turn == Turn.ROUNDABOUT && at > next.atM -> max(0.0, next.doneM - at)
                else -> toGo
            },
            remainingM = remaining,
            remainingS = route.timeS * remaining / route.totalM,
            spoken = spoken,
            distanceToLightM = route.lightsM.firstOrNull { it >= at }?.let { it - at }?.takeIf { it <= LIGHT_AHEAD_M },
            lanes = shown?.lanes ?: next.lanes.takeIf { toGo <= LANES_AHEAD_M }.orEmpty(),
            arrow = if (shown == null) next.arrow else null,
        )
    }

    /**
     * What to say of crossing [i] now, if anything. [from] is where the road to it began: the end of the maneuver before.
     * Of crossings one after another, as in the blocks of a city, only the first is said.
     */
    private fun straightSpoken(route: FollowedRoute, i: Int, at: Double, from: Double): Spoken? {
        val crossing = route.straightsM[i]
        val before = route.straightsM.getOrNull(i - 1)?.takeIf { it > from }
        if (before != null && crossing - before <= SAME_WAY_ON_M) return null
        val gap = crossing - (before ?: from)
        val cue = cueAt(STRAIGHT_CUES_M, max(0.0, crossing - at), gap) ?: return null
        val key = "$name/straight $i/${cue.toInt()}"
        if (key == announcedStraight) return null
        announcedStraight = key
        val lanes = route.straights.first { it.said && it.atM == crossing }.lanes
        return Spoken(key, Turn.STRAIGHT, 0, inMeters(cue, gap), lanesAt(STRAIGHT_CUES_M, cue, gap, lanes))
    }

    /** The cue that is due [toGo] meters before something, of those that fit in the [gap] before it; a short gap has one, due at once. */
    private fun cueAt(cues: List<Double>, toGo: Double, gap: Double): Double? =
        cues.filter { gap > it }.ifEmpty { listOf(max(gap, NEAR_M)) }.filter { toGo <= it }.minOrNull()

    /** [lanes] in words at the cue that names them: the first from [LANES_CUE_M] on, of those that fit in the [gap]. */
    private fun lanesAt(cues: List<Double>, cue: Double, gap: Double, lanes: List<RouteLane>): LaneChoice? {
        val first = cues.filter { gap > it && it <= LANES_CUE_M }.maxOrNull()
        return if (first == null || cue == first) LaneChoice.of(lanes) else null
    }

    /** The distance a cue names; the last cue of a stretch, and a stretch with no distance to name, name none. */
    private fun inMeters(cue: Double, gap: Double): Int? = if (cue >= gap || cue <= NEAR_M) null else cue.toInt()

    private companion object {
        /** Where the spoken cues come before a maneuver. */
        val CUES_M = listOf(800.0, 300.0, 80.0)
        const val NEAR_M = 80.0

        /** From this far before a crossing to go straight over it stands in for the turn after it. */
        const val STRAIGHT_AHEAD_M = 300.0
        val STRAIGHT_CUES_M = listOf(STRAIGHT_AHEAD_M, NEAR_M)

        /** A crossing this close after the last one is the same way on, and is shown but not said. */
        const val SAME_WAY_ON_M = 200.0

        /** A truck this near the line has got to the route. The road beyond the fence of a yard is farther. */
        const val REACHED_M = 10.0

        /** A route begins no farther from the truck than this: from more, the truck is somewhere along it. */
        const val START_REACH_M = 500.0

        /** A truck this much farther from where the route begins than it was goes elsewhere. The PC judges the same. */
        const val ASTRAY_M = 45.0

        /** A maneuver is behind the truck once it is this far past it. */
        const val PASSED_M = 5.0

        /** A traffic light is told of from this far before it. */
        const val LIGHT_AHEAD_M = 500.0

        /** The lanes of a maneuver are shown from this far before it, and named from this far. */
        const val LANES_AHEAD_M = 500.0
        const val LANES_CUE_M = 300.0
    }
}
