package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.RouteLane
import kotlin.math.abs

/** The lanes into a junction [atM] meters along the route, from left to right. */
internal class LaneRow(val atM: Double, val lanes: List<RouteLane>)

/** Which lanes to use, as far as it can be said in a few words. */
data class LaneChoice(val side: Side, val count: Int) {
    /** The part of the road the lanes are on. */
    enum class Side { LEFT, MIDDLE, RIGHT }

    companion object {
        /** Null when no lane is to be used, when all are, when others lie between those that are, and when they are neither at a side nor in the very middle. */
        fun of(lanes: List<RouteLane>): LaneChoice? {
            val used = lanes.indices.filter { lanes[it].used }
            if (used.isEmpty() || used.size == lanes.size || used.last() - used.first() + 1 != used.size) return null
            val side = when {
                used.first() == 0 -> Side.LEFT
                used.last() == lanes.lastIndex -> Side.RIGHT
                // Of four lanes the second is as much in the middle as the third.
                used.first() == lanes.lastIndex - used.last() -> Side.MIDDLE
                else -> return null
            }
            return LaneChoice(side, used.size)
        }
    }
}

private val leftWays = setOf(LaneWay.SHARP_LEFT, LaneWay.LEFT, LaneWay.SLIGHT_LEFT)
private val rightWays = setOf(LaneWay.SHARP_RIGHT, LaneWay.RIGHT, LaneWay.SLIGHT_RIGHT)

/** Whether an arrow this way is one for [turn]: to the same side, however sharp each of the two says it is. */
fun LaneWay.isFor(turn: Turn?): Boolean = when (turn) {
    Turn.LEFT, Turn.SLIGHT_LEFT, Turn.SHARP_LEFT, Turn.KEEP_LEFT, Turn.EXIT_LEFT -> this in leftWays
    Turn.RIGHT, Turn.SLIGHT_RIGHT, Turn.SHARP_RIGHT, Turn.KEEP_RIGHT, Turn.EXIT_RIGHT -> this in rightWays
    Turn.UTURN -> this == LaneWay.UTURN
    Turn.STRAIGHT -> this == LaneWay.THROUGH
    Turn.ROUNDABOUT, Turn.FERRY, Turn.TRAIN, Turn.CROSSING, null -> false
}

/** Of the arrows that all lanes to use have, the one nearest to a road that turns [degrees]. */
internal fun arrowFor(degrees: Double, lanes: List<RouteLane>): LaneWay? = lanes.filter { it.used }
    .map { it.ways.toSet() }
    .reduceOrNull { all, ways -> all intersect ways }
    ?.minByOrNull { way ->
        val off = abs(degrees - way.degrees)
        minOf(off, 360 - off)
    }

/** The middle of the turns the PC names so. */
private val LaneWay.degrees: Double
    get() = when (this) {
        LaneWay.SHARP_LEFT -> -135.0
        LaneWay.LEFT -> -85.0
        LaneWay.SLIGHT_LEFT -> -45.0
        LaneWay.THROUGH, LaneWay.UNKNOWN -> 0.0
        LaneWay.SLIGHT_RIGHT -> 45.0
        LaneWay.RIGHT -> 85.0
        LaneWay.SHARP_RIGHT -> 135.0
        LaneWay.UTURN -> 180.0
    }

/** Whether an arrow on a lane to use shows the way [turn] goes. */
internal fun LaneRow.shows(turn: Turn): Boolean = lanes.any { lane -> lane.used && lane.ways.any { it.isFor(turn) } }

/** What to tell of lanes that belong to no maneuver: straight on, unless their arrows all bear to one side. */
internal fun LaneRow.turn(): Turn {
    val ways = lanes.filter { it.used }.flatMap { it.ways }
    return when {
        ways.isEmpty() || !(leftWays + rightWays).containsAll(ways) -> Turn.STRAIGHT
        leftWays.containsAll(ways) -> Turn.KEEP_LEFT
        rightWays.containsAll(ways) -> Turn.KEEP_RIGHT
        else -> Turn.STRAIGHT
    }
}
