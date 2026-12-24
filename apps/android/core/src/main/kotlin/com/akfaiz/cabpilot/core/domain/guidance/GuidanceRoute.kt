package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.ForkSide
import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.RouteFork
import com.akfaiz.cabpilot.core.domain.RouteLane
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

    /** Go straight on over a crossing. */
    STRAIGHT,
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
 * for a ferry or train that is over the water, as the way to the ship is part of its line, and for a junction or
 * roundabout where the truck is through it. The road goes on at [endM].
 * [lanes] are those to choose from, from left to right; none when any will do or the PC does not know. [arrow] is the one
 * of their arrows that shows the way through a roundabout, which the [turn] does not say.
 */
class Maneuver(
    val atM: Double,
    val turn: Turn?,
    val exit: Int = 0,
    val doneM: Double = atM,
    val endM: Double = atM,
    val lanes: List<RouteLane> = emptyList(),
    val arrow: LaneWay? = null,
    /** How far the road turns over a roundabout, in degrees, positive to the right. */
    private val degrees: Double? = null,
) {
    internal fun with(lanes: List<RouteLane>) =
        Maneuver(atM, turn, exit, doneM, endM, lanes, degrees?.let { arrowFor(it, lanes) }, degrees)
}

/**
 * A crossing to go straight on over, [atM] meters along the route, or ([said] false) a place where only the lane matters,
 * as beside a motorway exit: that is shown and not said. The truck is through it at [doneM].
 */
internal class Straight(val atM: Double, val doneM: Double, val turn: Turn, val lanes: List<RouteLane>, val said: Boolean)

/**
 * The route the PC sent, with its turns. The line is in game meters (x east, z south). The PC says which stretches of
 * it are junctions and roundabouts, and the turns are taken there. It also says where a truck is along it.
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
    /** Where it goes straight on, in order. None is beside a maneuver. */
    internal val straights: List<Straight> = emptyList(),
) {
    /** Where it goes straight on over a crossing the driver is told of, in meters along the route, in order. */
    val straightsM: List<Double> = straights.filter { it.said }.map { it.atM }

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

    /** How far a place is from the line. */
    internal fun offM(x: Double, z: Double): Double = closest(x, z, 0.0, totalM)?.second ?: Double.MAX_VALUE

    /** Whether it leads from the same place to the same place over the same length. */
    internal fun isAs(other: FollowedRoute): Boolean =
        abs(totalM - other.totalM) <= SAME_M && apart(0.0, other, 0.0) <= SAME_M && apart(totalM, other, other.totalM) <= SAME_M

    private fun apart(at: Double, other: FollowedRoute, otherAt: Double): Double {
        val (x, z) = pointAt(at)
        val (otherX, otherZ) = other.pointAt(otherAt)
        return hypot(x - otherX, z - otherZ)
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
        private const val SAME_M = 1.0
        private const val LOOK_BACK_M = 50.0
        private const val LOOK_AHEAD_M = 400.0
    }
}

object GuidanceRoute {
    /** A split this close to a turn is not announced beside it. */
    private const val MIN_BETWEEN_TURNS_M = 60.0

    /** A crossing gone straight over this close before a maneuver is not announced: the driver has to get ready for that. */
    private const val STRAIGHT_BEFORE_TURN_M = 100.0

    /** Two things the PC names at one place are no farther apart than this. */
    private const val SAME_PLACE_M = 5.0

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
        val rows = route.lanes.filter { it.point in along.indices && it.lanes.any(RouteLane::used) }
            .map { row -> LaneRow(along[row.point], row.lanes.map { it.copy(ways = it.ways - LaneWay.UNKNOWN) }) }
        val maneuvers = withForks(shell, atStretches(shell, route.stretches), route.forks, route.stretches).map { it.with(lanesFor(it, rows)) } +
            Maneuver(total, null)
        val seconds = route.timeS?.toDouble()?.takeIf { it.isFinite() && it > 0 } ?: (total / DEFAULT_MPS)
        val lights = route.lights.filter { it in along.indices }.map { along[it] }.sorted()
        return FollowedRoute(xs.toDoubleArray(), zs.toDoubleArray(), along, maneuvers, seconds, lights, straights(shell, maneuvers, route.forks, rows) { throughJunction(shell, route.stretches, it) })
    }

    private const val DEFAULT_MPS = 13.0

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

    /** No split, crossing or place to turn round is announced this close to the start or to the end. */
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
        /** How far the road turns from before [span] to after it. */
        fun turned(span: Span): Double {
            val start = max(span.floor, span.from - APPROACH_M)
            val end = min(span.ceiling, span.to + APPROACH_M)
            // Right after or before an opposite turn, or at an end of the route, there is no road to look at, only
            // the junction's own end.
            val before = if (span.from - start < MIN_APPROACH_M) {
                entryBearing(shell, span.from, span.to)
            } else {
                bearing(shell.pointAt(max(0.0, start)), shell.pointAt(span.from))
            }
            val after = if (end - span.to < MIN_APPROACH_M) {
                exitBearing(shell, span.from, span.to)
            } else {
                bearing(shell.pointAt(span.to), shell.pointAt(min(total, end)))
            }
            return signedDifference(before, after)
        }
        val turns = ArrayList<Maneuver>()
        for (span in spans) {
            // The turn out of a yard and the one into it are at the very ends, and a route worked out at the terminal
            // begins with the ferry. The place to turn round is not told so near them.
            if (span.kind == StretchKind.U_TURN && (span.from < GRAPH_FROM_ENDS_M || span.from > total - GRAPH_FROM_ENDS_M)) continue
            when (span.kind) {
                StretchKind.ROUNDABOUT -> {
                    val off = throughAt(shell, span.from, span.to)
                    turns.add(Maneuver(span.from, Turn.ROUNDABOUT, span.exit, doneM = off, endM = off, degrees = turned(span)))
                }
                StretchKind.U_TURN -> turns.add(Maneuver(span.from, Turn.UTURN))
                StretchKind.JUNCTION -> {
                    val degrees = turned(span)
                    if (abs(degrees) >= JUNCTION_MIN_DEGREES) {
                        val through = throughAt(shell, span.from, min(span.to, span.from + MERGE_SPAN_M))
                        turns.add(Maneuver(span.from, Turn.of(degrees), doneM = through, endM = through))
                    }
                }
                // The game puts the truck from one end to the other, so past the middle of the last line it is over.
                StretchKind.LINE -> turns.add(Maneuver(span.from, span.boards, doneM = (span.lastFrom + span.to) / 2, endM = span.to))
                StretchKind.UNKNOWN -> Unit
            }
        }
        return turns
    }

    /** Where the truck is through what lies between [from] and [to]. Where the route ends there the arrival still comes next. */
    private fun throughAt(shell: FollowedRoute, from: Double, to: Double): Double = max(from, min(to, shell.totalM - APPROACH_M))

    /**
     * Where the truck is through the junction of [stretches] that [at] is in, or [at] itself where there is none. Of an
     * interchange built as one junction only the beginning counts: what comes next is to be seen in time.
     */
    private fun throughJunction(shell: FollowedRoute, stretches: List<RouteStretch>, at: Double): Double {
        val end = stretches
            .filter { it.kind == StretchKind.JUNCTION && it.firstPoint in 0 until shell.pointCount && it.lastPoint in it.firstPoint until shell.pointCount }
            .firstOrNull { shell.alongAt(it.firstPoint) <= at + SAME_PLACE_M && shell.alongAt(it.lastPoint) > at }
            ?.let { shell.alongAt(it.lastPoint) } ?: return at
        return throughAt(shell, at, min(end, at + MERGE_SPAN_M))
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
    private fun withForks(shell: FollowedRoute, turns: List<Maneuver>, forks: List<RouteFork>, stretches: List<RouteStretch>): List<Maneuver> {
        val all = ArrayList(turns)
        for (fork in forks) {
            if (fork.point !in 0 until shell.pointCount) continue
            val at = shell.alongAt(fork.point)
            if (at < GRAPH_FROM_ENDS_M || at > shell.totalM - GRAPH_FROM_ENDS_M) continue
            val turn = when (fork.side) {
                ForkSide.LEFT -> Turn.KEEP_LEFT
                ForkSide.RIGHT -> Turn.KEEP_RIGHT
                ForkSide.STRAIGHT, ForkSide.UNKNOWN -> continue
            }
            if (all.none { abs(it.atM - at) < MIN_BETWEEN_TURNS_M }) {
                val through = throughJunction(shell, stretches, at)
                all.add(Maneuver(at, turn, doneM = through, endM = through))
            }
        }
        return all.sortedBy { it.atM }
    }

    /**
     * The lanes to be in for [maneuver]: of the junctions that make it up those of the first whose arrows show the way
     * it goes, else of the first, else of one close before it, where the lanes are already chosen. A roundabout has those
     * it is entered by.
     */
    private fun lanesFor(maneuver: Maneuver, rows: List<LaneRow>): List<RouteLane> {
        val turn = maneuver.turn ?: return emptyList()
        if (turn.boards) return emptyList()
        val spanM = if (turn == Turn.ROUNDABOUT) SAME_PLACE_M else MERGE_SPAN_M
        val own = rows.filter { it.atM >= maneuver.atM - SAME_PLACE_M && it.atM <= maneuver.atM + spanM }
        val row = own.firstOrNull { it.shows(turn) } ?: own.firstOrNull()
            ?: rows.lastOrNull { it.atM < maneuver.atM && it.atM > maneuver.atM - STRAIGHT_BEFORE_TURN_M }
        return row?.lanes.orEmpty()
    }

    /**
     * The crossings of [forks] to go straight over with their lanes, and the other junctions of [rows], without those
     * beside one of the [maneuvers].
     */
    private fun straights(
        shell: FollowedRoute,
        maneuvers: List<Maneuver>,
        forks: List<RouteFork>,
        rows: List<LaneRow>,
        throughAt: (Double) -> Double,
    ): List<Straight> {
        val crossings = forks.filter { it.side == ForkSide.STRAIGHT && it.point in 0 until shell.pointCount }.map { fork ->
            val at = shell.alongAt(fork.point)
            Straight(at, throughAt(at), Turn.STRAIGHT, rows.lastOrNull { it.isAt(at) }?.lanes.orEmpty(), said = true)
        }
        val others = rows.filter { row -> crossings.none { row.isAt(it.atM) } }.map { Straight(it.atM, throughAt(it.atM), it.turn(), it.lanes, said = false) }
        return (crossings + others).filter { place ->
            val at = place.atM
            at >= GRAPH_FROM_ENDS_M && maneuvers.none { at > it.atM - STRAIGHT_BEFORE_TURN_M && at < clearOf(it) }
        }.sortedBy { it.atM }.fold(emptyList()) { kept, place ->
            // The second of two junctions this close leaves no time to change lanes.
            val last = kept.lastOrNull()
            if (!place.said && last != null && place.atM - last.atM < MERGE_SPAN_M) kept else kept + place
        }
    }

    /** From where on a crossing behind [maneuver] is one of its own. */
    private fun clearOf(maneuver: Maneuver): Double =
        if (maneuver.turn?.boards == true) maneuver.endM + MIN_BETWEEN_TURNS_M else max(maneuver.endM, maneuver.atM + MIN_BETWEEN_TURNS_M)

    /** Whether these are the lanes into the crossing [crossingM] meters along: that is where its light is, which can be well inside it. */
    private fun LaneRow.isAt(crossingM: Double) = atM >= crossingM - MERGE_SPAN_M && atM <= crossingM + SAME_PLACE_M

    /** Clockwise degrees from north (up is -z), 0..360. */
    private fun bearing(a: Pair<Double, Double>, b: Pair<Double, Double>): Double =
        (Math.toDegrees(atan2(b.first - a.first, -(b.second - a.second))) + 360.0) % 360.0

    /** `to - from` as a turn: -180..180, positive to the right (clockwise). */
    private fun signedDifference(from: Double, to: Double): Double = (to - from + 540.0) % 360.0 - 180.0
}
