package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.ForkSide
import com.akfaiz.cabpilot.core.domain.RouteFork
import com.akfaiz.cabpilot.core.domain.RouteStretch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.StretchKind
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/** How a turn goes, from how far the road's direction changes. */
enum class Turn {
    LEFT,
    RIGHT,
    SLIGHT_LEFT,
    SLIGHT_RIGHT,
    SHARP_LEFT,
    SHARP_RIGHT,
    UTURN,

    /** A roundabout; which exit is in [Maneuver.exit]. */
    ROUNDABOUT,

    /** Board a ferry: the route leaves the road. */
    FERRY,

    /** Board a train. */
    TRAIN,

    /** Board one of the two, where the PC does not know which. */
    CROSSING,

    /** Take the left side where the road parts: an exit, or a split. */
    KEEP_LEFT,
    KEEP_RIGHT,
    ;

    /** Whether something else carries the truck from here. */
    val boards: Boolean get() = this == FERRY || this == TRAIN || this == CROSSING

    companion object {
        /** The turn for a change of direction of [degrees], positive to the right (clockwise). */
        fun of(degrees: Double): Turn {
            val size = abs(degrees)
            val right = degrees > 0
            return when {
                size >= UTURN_DEGREES -> UTURN
                size >= SHARP_DEGREES -> if (right) SHARP_RIGHT else SHARP_LEFT
                size >= REGULAR_DEGREES -> if (right) RIGHT else LEFT
                else -> if (right) SLIGHT_RIGHT else SLIGHT_LEFT
            }
        }

        private const val UTURN_DEGREES = 160.0
        private const val SHARP_DEGREES = 110.0
        private const val REGULAR_DEGREES = 60.0
    }
}

/**
 * Something to do [atM] meters along the route: a turn, or (`turn` null) the arrival at its end. For a roundabout,
 * [exit] is the exit to take (1 is the first after the entry), 0 when the PC does not know it. It is done at [doneM]:
 * for a ferry or train that is over the water, as the way to the ship is part of its line. The road goes on at [endM].
 */
class Maneuver(val atM: Double, val turn: Turn?, val exit: Int = 0, val doneM: Double = atM, val endM: Double = atM)

/**
 * The route the PC sent, with its turns. The line is in game meters (x east, z south). Where the
 * PC says which stretches of it are junctions and roundabouts the turns are taken there; an older PC says nothing and
 * the turns are found from the line's own bends. It also says where a truck is along it.
 */
class FollowedRoute internal constructor(
    private val xs: DoubleArray,
    private val zs: DoubleArray,
    private val along: DoubleArray,
    /** In order along the route; the last is the arrival. */
    val maneuvers: List<Maneuver>,
    val timeS: Double,
    /** Where the traffic lights are, in meters along the route, in order. */
    val lightsM: List<Double> = emptyList(),
) {
    val totalM: Double get() = along.last()

    /** How many points the line has. */
    internal val pointCount: Int get() = along.size

    /** Meters along the route at point [i] of the line. */
    internal fun alongAt(i: Int): Double = along[i]

    /** The point `s` meters along the route. */
    internal fun pointAt(s: Double): Pair<Double, Double> {
        val i = segmentAt(s)
        val span = along[i + 1] - along[i]
        val t = if (span <= 0.0) 0.0 else ((s - along[i]) / span).coerceIn(0.0, 1.0)
        return (xs[i] + (xs[i + 1] - xs[i]) * t) to (zs[i] + (zs[i + 1] - zs[i]) * t)
    }

    /** The segment (its first point) that `s` meters along the route falls on. */
    private fun segmentAt(s: Double): Int {
        var lo = 0
        var hi = along.size - 1
        while (hi - lo > 1) {
            val mid = (lo + hi) / 2
            if (along[mid] <= s) lo = mid else hi = mid
        }
        return lo
    }

    /**
     * How far along the route a truck at ([x], [z]) is, or null when it is not on the route (farther than
     * [ON_ROUTE_M]). With [near], the place it was last, only the stretch around that is looked at first: a
     * route that goes out and comes back along the same road does not make the truck jump to the other pass.
     */
    fun locate(x: Double, z: Double, near: Double?): Double? {
        if (near != null) {
            closest(x, z, max(0.0, near - LOOK_BACK_M), min(totalM, near + LOOK_AHEAD_M))
                ?.takeIf { it.second <= ON_ROUTE_M }
                ?.let { return it.first }
        }
        return closest(x, z, 0.0, totalM)?.takeIf { it.second <= ON_ROUTE_M }?.first
    }

    /** The nearest point of the route between [from] and [to] meters: how far along it is, and how far away. */
    private fun closest(x: Double, z: Double, from: Double, to: Double): Pair<Double, Double>? {
        var best: Pair<Double, Double>? = null
        for (i in segmentAt(from) until along.size - 1) {
            if (along[i] > to) break
            val dx = xs[i + 1] - xs[i]
            val dz = zs[i + 1] - zs[i]
            val len2 = dx * dx + dz * dz
            val t = if (len2 < 1e-9) 0.0 else (((x - xs[i]) * dx + (z - zs[i]) * dz) / len2).coerceIn(0.0, 1.0)
            val d = hypot(x - (xs[i] + t * dx), z - (zs[i] + t * dz))
            if (best == null || d < best.second) best = (along[i] + t * (along[i + 1] - along[i])) to d
        }
        return best
    }

    companion object {
        /** A truck farther than this from the route is off it. */
        const val ON_ROUTE_M = 60.0
        private const val LOOK_BACK_M = 50.0
        private const val LOOK_AHEAD_M = 400.0
    }
}

object GuidanceRoute {
    /** A bend is a turn when the road's direction changes by at least this much (degrees). */
    const val TURN_MIN_DEGREES = 35.0

    /** The line is looked at in steps of this many meters. */
    private const val SAMPLE_M = 5.0

    /** The direction is taken over this many meters before and after a point, leaving a gap for the bend itself. */
    private const val WINDOW_M = 30.0
    private const val GAP_M = 10.0

    /** Two turns are this far apart at least; the sharper one of two closer bends is the one that counts. */
    private const val MIN_BETWEEN_TURNS_M = 60.0

    /** No turn is announced this close to the start or to the end. */
    private const val MIN_FROM_ENDS_M = 50.0

    /** The PC's route as one to follow, or null when it is not ready or has no length. */
    fun build(route: RouteUpdate): FollowedRoute? {
        if (!route.isReady) return null
        val xs = ArrayList<Double>(route.line.size / 2)
        val zs = ArrayList<Double>(route.line.size / 2)
        for (i in 0 until route.line.size - 1 step 2) {
            val x = route.line[i].toDouble()
            val z = route.line[i + 1].toDouble()
            if (x.isFinite() && z.isFinite()) {
                xs.add(x)
                zs.add(z)
            }
        }
        if (xs.size < 2) return null
        val along = DoubleArray(xs.size)
        for (i in 1 until xs.size) along[i] = along[i - 1] + hypot(xs[i] - xs[i - 1], zs[i] - zs[i - 1])
        val total = along.last()
        if (total < 1.0) return null

        val shell = FollowedRoute(xs.toDoubleArray(), zs.toDoubleArray(), along, emptyList(), 0.0)
        val turns = route.stretches?.let { withForks(shell, atStretches(shell, it), route.forks) } ?: atBends(shell)
        val seconds = route.timeS?.toDouble()?.takeIf { it.isFinite() && it > 0 } ?: (total / DEFAULT_MPS)
        val lights = route.lights.filter { it in along.indices }.map { along[it] }.sorted()
        return FollowedRoute(xs.toDoubleArray(), zs.toDoubleArray(), along, turns + Maneuver(total, null), seconds, lights)
    }

    private const val DEFAULT_MPS = 13.0

    /** The turns found from the bends of the line: all an older PC lets us know. */
    private fun atBends(shell: FollowedRoute): List<Maneuver> {
        val total = shell.totalM
        val turns = ArrayList<Maneuver>()
        for (bend in bends(shell)) {
            val farEnough = turns.lastOrNull()?.let { bend.at - it.atM >= MIN_BETWEEN_TURNS_M } ?: true
            if (bend.at in MIN_FROM_ENDS_M..(total - MIN_FROM_ENDS_M) && farEnough) {
                turns.add(Maneuver(bend.at, Turn.of(bend.degrees)))
            }
        }
        return turns
    }

    /** A junction is a turn when the road's direction changes by at least this much (degrees). */
    const val JUNCTION_MIN_DEGREES = 30.0

    /** Two junctions this close are one: a crossing of two carriageways is two prefabs a few meters apart. */
    private const val MERGE_GAP_M = 30.0

    /** The road is looked at over this many meters before a junction and after it. */
    private const val APPROACH_M = 30.0

    /** Junctions merged into one reach no farther than this: a chain of them is not one crossing. */
    private const val MERGE_SPAN_M = 60.0

    /** A road shorter than this between two junctions that turn opposite ways says nothing of its direction. */
    private const val MIN_APPROACH_M = 5.0

    /** A junction's own direction is taken over this much of its ends. */
    private const val TANGENT_M = 3.0

    /** No maneuver is announced this close to the start or to the end of a route that says where its junctions are. */
    private const val GRAPH_FROM_ENDS_M = 20.0

    /**
     * The turns of a route whose junctions the PC named: the road's direction is compared before and after each
     * one, so a bend in the open road is never a turn, and a turn is announced where the junction begins. Junctions
     * close together are one, up to [MERGE_SPAN_M] in all and unless they turn opposite ways: a left and then a
     * right would cancel out. A
     * roundabout is one maneuver with its exit, a turn round at the end of a road another, and so is boarding a
     * ferry or train line.
     */
    private fun atStretches(shell: FollowedRoute, stretches: List<RouteStretch>): List<Maneuver> {
        val total = shell.totalM
        val points = shell.pointCount
        // Each stretch as (kind, exit, start meters, end meters); a stretch whose indices do not fit is dropped.
        class Span(val kind: StretchKind, val exit: Int, val from: Double, var to: Double, val boards: Turn) {
            /** The last junction or line merged in began here. */
            var lastFrom = from

            /** Junctions next to it that turn the opposite way: the road beyond them is not this one's. */
            var floor = 0.0
            var ceiling = total
        }
        val spans = ArrayList<Span>()
        for (s in stretches) {
            if (s.firstPoint !in 0 until points || s.lastPoint !in s.firstPoint until points) continue
            val from = shell.alongAt(s.firstPoint)
            val to = shell.alongAt(s.lastPoint)
            val last = spans.lastOrNull()
            // Junctions this close are one crossing, and lines this close one passage.
            val merges = s.kind == StretchKind.JUNCTION || s.kind == StretchKind.LINE
            val near = merges && last != null && last.kind == s.kind && from - last.to <= MERGE_GAP_M &&
                (s.kind != StretchKind.JUNCTION || to - last.from <= MERGE_SPAN_M)
            val opposite = near && s.kind == StretchKind.JUNCTION &&
                opposed(ownTurn(shell, last.lastFrom, last.to), ownTurn(shell, from, to))
            if (near && !opposite) {
                last.to = to
                last.lastFrom = from
            } else {
                // Of lines that are one passage the first is the one to board.
                val boards = if (s.train == null) Turn.CROSSING else if (s.train) Turn.TRAIN else Turn.FERRY
                val span = Span(s.kind, s.exit, from, to, boards)
                if (opposite) {
                    span.floor = last.to
                    last.ceiling = from
                }
                spans.add(span)
            }
        }
        val turns = ArrayList<Maneuver>()
        for (span in spans) {
            // A route worked out at the terminal begins with the ferry.
            val tooSoon = span.from < GRAPH_FROM_ENDS_M && span.kind != StretchKind.LINE
            if (tooSoon || span.from > total - GRAPH_FROM_ENDS_M) continue
            when (span.kind) {
                StretchKind.ROUNDABOUT -> turns.add(Maneuver(span.from, Turn.ROUNDABOUT, span.exit))
                StretchKind.U_TURN -> turns.add(Maneuver(span.from, Turn.UTURN))
                StretchKind.JUNCTION -> {
                    val start = max(span.floor, span.from - APPROACH_M)
                    val end = min(span.ceiling, span.to + APPROACH_M)
                    // Right after or before an opposite turn there is no road to look at, only the junction's own end.
                    val before = if (span.floor > 0.0 && span.from - start < MIN_APPROACH_M) {
                        entryBearing(shell, span.from, span.to)
                    } else {
                        bearing(shell.pointAt(max(0.0, start)), shell.pointAt(span.from))
                    }
                    val after = if (span.ceiling < total && end - span.to < MIN_APPROACH_M) {
                        exitBearing(shell, span.from, span.to)
                    } else {
                        bearing(shell.pointAt(span.to), shell.pointAt(min(total, end)))
                    }
                    val degrees = signedDifference(before, after)
                    if (abs(degrees) >= JUNCTION_MIN_DEGREES) turns.add(Maneuver(span.from, Turn.of(degrees)))
                }
                // The game puts the truck from one end to the other, so past the middle of the last line it is over.
                StretchKind.LINE -> turns.add(Maneuver(span.from, span.boards, doneM = (span.lastFrom + span.to) / 2, endM = span.to))
                StretchKind.UNKNOWN -> Unit
            }
        }
        return turns
    }

    private fun entryBearing(shell: FollowedRoute, from: Double, to: Double): Double =
        bearing(shell.pointAt(from), shell.pointAt(min(to, from + TANGENT_M)))

    private fun exitBearing(shell: FollowedRoute, from: Double, to: Double): Double =
        bearing(shell.pointAt(max(from, to - TANGENT_M)), shell.pointAt(to))

    /** How far the direction changes inside one junction. */
    private fun ownTurn(shell: FollowedRoute, from: Double, to: Double): Double =
        signedDifference(entryBearing(shell, from, to), exitBearing(shell, from, to))

    private fun opposed(a: Double, b: Double): Boolean =
        abs(a) >= JUNCTION_MIN_DEGREES && abs(b) >= JUNCTION_MIN_DEGREES && (a > 0) != (b > 0)

    /**
     * [turns] with the splits the PC named added, in order. A split beside a turn says nothing the turn does not.
     */
    private fun withForks(shell: FollowedRoute, turns: List<Maneuver>, forks: List<RouteFork>): List<Maneuver> {
        val all = ArrayList(turns)
        for (fork in forks) {
            if (fork.point !in 0 until shell.pointCount) continue
            val at = shell.alongAt(fork.point)
            if (at < GRAPH_FROM_ENDS_M || at > shell.totalM - GRAPH_FROM_ENDS_M) continue
            val turn = when (fork.side) {
                ForkSide.LEFT -> Turn.KEEP_LEFT
                ForkSide.RIGHT -> Turn.KEEP_RIGHT
                ForkSide.UNKNOWN -> continue
            }
            if (all.none { abs(it.atM - at) < MIN_BETWEEN_TURNS_M }) all.add(Maneuver(at, turn))
        }
        return all.sortedBy { it.atM }
    }

    class Bend(val at: Double, val degrees: Double)

    /** The turns of a line: where along it (meters) and by how many degrees (positive to the right). */
    internal fun bends(route: FollowedRoute): List<Bend> {
        val total = route.totalM
        val count = (total / SAMPLE_M).toInt() + 1
        if (count < 2) return emptyList()
        val samples = List(count) { route.pointAt(minOf(it * SAMPLE_M, total)) }
        val window = (WINDOW_M / SAMPLE_M).toInt()
        val gap = (GAP_M / SAMPLE_M).toInt()
        val turn = DoubleArray(count)
        for (k in 0 until count) {
            if (k - gap - window < 0 || k + gap + window >= count) continue
            val before = bearing(samples[k - gap - window], samples[k - gap])
            val after = bearing(samples[k + gap], samples[k + gap + window])
            turn[k] = signedDifference(before, after)
        }
        // A bend is the peak of the turning inside a run of it.
        val found = ArrayList<Bend>()
        var k = 0
        while (k < count) {
            if (abs(turn[k]) < TURN_MIN_DEGREES) {
                k++
                continue
            }
            var peak = k
            var end = k
            while (end < count && abs(turn[end]) >= TURN_MIN_DEGREES * 0.6) {
                if (abs(turn[end]) > abs(turn[peak])) peak = end
                end++
            }
            found.add(Bend(peak * SAMPLE_M, turn[peak]))
            k = end
        }
        return found
    }

    /** Clockwise degrees from north (up is -z), 0..360. */
    private fun bearing(a: Pair<Double, Double>, b: Pair<Double, Double>): Double =
        (Math.toDegrees(atan2(b.first - a.first, -(b.second - a.second))) + 360.0) % 360.0

    /** `to - from` as a turn: -180..180, positive to the right (clockwise). */
    private fun signedDifference(from: Double, to: Double): Double = (to - from + 540.0) % 360.0 - 180.0
}
