package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.RouteLane
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.roundToInt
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
    /** What to do right after it, once it is near enough; null when there is time to say that later. */
    val then: Then? = null,
)

/** The maneuver that follows another one closely. For a roundabout, [exit] is the exit to take, 0 when not known. */
data class Then(val turn: Turn, val exit: Int = 0)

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
    /** What to do right after it. */
    val then: Then? = null,
    /** On a roundabout, right before its exit: leave it now. Worth nothing late, so it waits for no other announcement. */
    val leaveNow: Boolean = false,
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
    private var told = Told("")
    private var toldStraight = Told("")

    /** The key of the last roundabout the driver was told to leave. */
    private var toldToLeave = ""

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
            told = Told("")
            toldStraight = Told("")
        }
        awaited = built
        _state.value = null
    }

    /** The truck's pose. Call only for snapshots that are fresh and of the map this route was drawn on. */
    fun onSnapshot(snapshot: TelemetrySnapshot) {
        val followed = route ?: return
        val pose = snapshot.position ?: return
        if (!pose.x.isFinite() || !pose.z.isFinite()) return
        val speed = snapshot.vehicle.speedMps
        if (awaited != null) {
            val toStart = toStartM(followed, pose.x, pose.z)
            if (toStart != null) {
                _state.value = guidanceOf(followed, -toStart, speed)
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
        _state.value = guidanceOf(followed, at, speed)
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
    private fun guidanceOf(route: FollowedRoute, at: Double, speedMps: Float?): Guidance {
        val list = route.maneuvers
        val index = list.indexOfFirst { it.doneM >= at - PASSED_M }.let { if (it < 0) list.lastIndex else it }
        val next = list[index]
        val toGo = max(0.0, next.atM - at)
        // Where the way to it began: the end of the maneuver before, or where the truck was when the route came.
        val from = list.getOrNull(index - 1)?.endM ?: -(startGapM ?: 0.0)
        val remaining = max(0.0, route.totalM - max(0.0, at))
        val then = list.getOrNull(index + 1)?.takeIf { next.turn?.boards != true && it.atM - next.endM <= THEN_M }
            ?.let { after -> after.turn?.let { Then(it, after.exit) } }

        val nearM = nearCueM(speedMps)
        // The turns are announced as if there were no crossings on the way. Where both are due the crossing, which is
        // nearer, is said first and the turn with the next snapshot.
        val straight = route.straightsM.indexOfFirst { it >= at - PASSED_M }
            .takeIf { it >= 0 && route.straightsM[it] < next.atM && route.straightsM[it] - at <= STRAIGHT_AHEAD_M }
        val spoken = straight?.let { straightSpoken(route, it, at, from, nearM) } ?: run {
            if (told.of != "$name/$index") told = Told("$name/$index")
            val cue = told.cue(listOf(EARLY_M, nearM), toGo, gap = next.atM - from)
            leaveSpoken(next, "$name/$index/off", at, speedMps)
                ?: cue?.let { Spoken(it.key, next.turn, next.exit, it.inMeters, LaneChoice.of(next.lanes).takeIf { _ -> it.first }, then) }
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
            then = then.takeIf { shown == null && toGo <= LANES_AHEAD_M },
        )
    }

    /**
     * What to say of crossing [i] now, if anything. [from] is where the road to it began: the end of the maneuver before.
     * Of crossings one after another, as in the blocks of a city, only the first is said.
     */
    private fun straightSpoken(route: FollowedRoute, i: Int, at: Double, from: Double, nearM: Double): Spoken? {
        val crossing = route.straightsM[i]
        val before = route.straightsM.getOrNull(i - 1)?.takeIf { it > from }
        if (before != null && crossing - before <= SAME_WAY_ON_M) return null
        if (toldStraight.of != "$name/straight $i") toldStraight = Told("$name/straight $i")
        val cue = toldStraight.cue(listOf(STRAIGHT_AHEAD_M, nearM), max(0.0, crossing - at), gap = crossing - (before ?: from)) ?: return null
        val lanes = route.straights.first { it.said && it.atM == crossing }.lanes
        return Spoken(cue.key, Turn.STRAIGHT, 0, cue.inMeters, LaneChoice.of(lanes).takeIf { cue.first })
    }

    /**
     * On a roundabout, the word to leave it, right before the place where the route does. On one left as soon as it is
     * entered the cue before it is enough.
     */
    private fun leaveSpoken(roundabout: Maneuver, key: String, at: Double, speedMps: Float?): Spoken? {
        val off = roundabout.offM?.takeIf { it - roundabout.atM >= LEAVE_AFTER_M } ?: return null
        if (toldToLeave == key || at <= roundabout.atM || at >= off || off - at > aheadM(speedMps, LEAVE_S, LEAVE_M, LEAVE_MOST_M)) return null
        toldToLeave = key
        return Spoken(key, roundabout.turn, roundabout.exit, null, leaveNow = true)
    }

    /** How far before a maneuver the last cue comes: time enough to brake for it at the speed the truck has. */
    private fun nearCueM(speedMps: Float?): Double =
        aheadM(speedMps, NEAR_S, NEAR_M, NEAR_MOST_M)

    /** How far the truck goes in [seconds], but at [least] and at [most] so many meters. */
    private fun aheadM(speedMps: Float?, seconds: Double, least: Double, most: Double): Double =
        (speedMps?.toDouble()?.takeIf { it.isFinite() } ?: 0.0).times(seconds).coerceIn(least, most)

    /** One announcement that is due. [inMeters] is null when it names no distance. */
    private class Cue(
        val key: String,
        val inMeters: Int?,
        /** The first of this maneuver, when the lanes are named. */
        val first: Boolean,
    )

    /** What was said of the maneuver or crossing [of]. */
    private class Told(val of: String) {
        private var last = -1

        /**
         * The cue due [toGo] meters before it, if it was not said yet. Of [cues], the farthest first, there are those that
         * fit in the [gap] before it; a short gap has only the last, due at once. The last names no distance.
         */
        fun cue(cues: List<Double>, toGo: Double, gap: Double): Cue? {
            val fits = cues.indices.filter { gap > cues[it] }
            val due = if (fits.isEmpty()) cues.lastIndex.takeIf { toGo <= max(gap, cues.last()) } else fits.lastOrNull { toGo <= cues[it] }
            if (due == null || due <= last) return null
            // A device that joins on the way comes to a cue late. Then the distance is the true one, and right before
            // the next cue there is nothing to say.
            val late = toGo < cues[due] * ON_TIME
            if (late && due < cues.lastIndex && toGo - cues[due + 1] < NEXT_CUE_M) return null
            val first = last < 0
            last = due
            if (due == cues.lastIndex) return Cue("$of/$due", null, first)
            val meters = if (late) (toGo / ROUND_M).roundToInt() * ROUND_M.toInt() else cues[due].toInt()
            return Cue("$of/$due", meters, first)
        }
    }

    private companion object {
        /** Where the spoken cues come before a maneuver; the last at [NEAR_S] by the speed of the truck, within these limits. */
        const val EARLY_M = 300.0
        const val NEAR_S = 6.0
        const val NEAR_M = 80.0
        const val NEAR_MOST_M = 160.0

        /**
         * The word to leave a roundabout comes [LEAVE_S] before the place, within these limits: time to hear it and signal,
         * and so near that the exit before is passed.
         */
        const val LEAVE_S = 2.0
        const val LEAVE_M = 12.0
        const val LEAVE_MOST_M = 25.0

        /** A roundabout left sooner than this after it is entered has no such word. */
        const val LEAVE_AFTER_M = 30.0

        /** A cue this much of its distance before a maneuver, or more, is on time. */
        const val ON_TIME = 0.9

        /** A late cue is left out this close to the next one. */
        const val NEXT_CUE_M = 100.0

        /** The distance of a late cue is told to the nearest of these. */
        const val ROUND_M = 50.0

        /** A maneuver this close behind another is told with it. */
        const val THEN_M = 100.0

        /** From this far before a crossing to go straight over it stands in for the turn after it. */
        const val STRAIGHT_AHEAD_M = 300.0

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

        /** The lanes of a maneuver, and what comes right after it, are shown from this far before it. */
        const val LANES_AHEAD_M = 500.0
    }
}
