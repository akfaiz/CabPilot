package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.RouteLane
import com.akfaiz.cabpilot.core.domain.LaneChoice
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.ui.theme.Cab
import kotlin.math.cos
import kotlin.math.sin

/**
 * The lanes to choose from side by side, over the whole width if they are to [fill] it, as the foot of a card, each with the arrow painted on it:
 * one to use is solid and bold on a tint, another faint and thin, so they differ by more than their color. Of a lane to use that leads several ways the one the
 * route takes stands out: [arrow], or those for [turn]. [choice] names the lanes to use where they lie together.
 */
@Composable
internal fun LaneArrows(lanes: List<RouteLane>, choice: LaneChoice?, turn: Turn, arrow: LaneWay?, size: Dp, modifier: Modifier = Modifier, fill: Boolean = true) {
    val words = laneWords(lanes, choice) { id, args -> stringResource(id, *args.toTypedArray()) }
    val ink = Cab.colors.ink
    Row(modifier.fillMaxWidth().semantics { contentDescription = words }, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        for (one in lanes) Box(
            Modifier.weight(1f, fill).then(if (fill) Modifier else Modifier.width(size + 12.dp)).background(if (one.used) Cab.colors.accentSoft else Cab.colors.soft).padding(vertical = 2.dp),
            contentAlignment = Alignment.Center,
        ) {
            // Where many lanes share a narrow card the arrows are as wide as their lane.
            Canvas(Modifier.width(size).aspectRatio(1f)) {
                val ways = one.ways.ifEmpty { listOf(LaneWay.THROUGH) }
                val taken = ways.filter { one.used && if (arrow != null) it == arrow else it.isFor(turn) }.ifEmpty { ways.takeIf { one.used }.orEmpty() }
                // The way taken last, over the others.
                for (way in ways - taken.toSet()) laneArrow(way, ways.size > 1, ink.copy(alpha = OtherAlpha), bold = false)
                for (way in taken) laneArrow(way, ways.size > 1, ink, bold = true)
            }
        }
    }
}

private const val OtherAlpha = 0.38f

/** One arrow up from the bottom of a lane and off [way]. Of [several] on a lane those to a side leave the middle clear. */
private fun DrawScope.laneArrow(way: LaneWay, several: Boolean, color: Color, bold: Boolean) {
    val w = size.width
    val stroke = w * if (bold) 0.13f else 0.075f
    val head = w * if (bold) 0.19f else 0.14f
    val degrees = when (way) {
        LaneWay.SHARP_LEFT -> -135f
        LaneWay.LEFT -> -90f
        LaneWay.SLIGHT_LEFT -> -45f
        LaneWay.THROUGH, LaneWay.UNKNOWN -> 0f
        LaneWay.SLIGHT_RIGHT -> 45f
        LaneWay.RIGHT -> 90f
        LaneWay.SHARP_RIGHT -> 135f
        LaneWay.UTURN -> -180f
    }
    val right = degrees > 0
    // An arrow alone is drawn in the middle of its lane, whichever way it bends.
    val stem = if (several || degrees == 0f) w * 0.5f else w * if (right) 0.38f else 0.62f
    val tip: Offset
    val path = Path().apply {
        moveTo(stem, w * 0.92f)
        when (way) {
            LaneWay.THROUGH, LaneWay.UNKNOWN -> {
                tip = Offset(stem, w * 0.26f)
                lineTo(tip.x, tip.y)
            }
            LaneWay.UTURN -> {
                tip = Offset(stem - w * 0.34f, w * 0.6f)
                lineTo(stem, w * 0.4f)
                cubicTo(stem, w * 0.14f, tip.x, w * 0.14f, tip.x, w * 0.4f)
                lineTo(tip.x, tip.y)
            }
            else -> {
                val side = if (right) 1f else -1f
                val bend = Offset(stem, w * if (way == LaneWay.SLIGHT_LEFT || way == LaneWay.SLIGHT_RIGHT) 0.55f else 0.42f)
                val reach = w * 0.3f
                val angle = Math.toRadians(degrees.toDouble())
                val out = Offset((sin(angle) * reach).toFloat(), (-cos(angle) * reach).toFloat())
                // A sharp turn comes back down beside the stem, so it goes out to the side first.
                val over = if (kotlin.math.abs(degrees) > 90f) Offset(side * w * 0.12f, -w * 0.1f) else Offset.Zero
                tip = bend + over + out
                lineTo(bend.x, bend.y + w * 0.12f)
                quadraticTo(bend.x + over.x * 0.2f, bend.y + over.y, (bend + over + out * 0.35f).x, (bend + over + out * 0.35f).y)
                lineTo(tip.x, tip.y)
            }
        }
    }
    drawPath(path, color, style = Stroke(stroke, cap = StrokeCap.Butt, join = StrokeJoin.Round))
    val angle = Math.toRadians(degrees.toDouble())
    val along = Offset(sin(angle).toFloat(), -cos(angle).toFloat())
    val across = Offset(-along.y, along.x)
    drawPath(
        Path().apply {
            val point = tip + along * head
            moveTo(point.x, point.y)
            (tip + across * head).let { lineTo(it.x, it.y) }
            (tip - across * head).let { lineTo(it.x, it.y) }
            close()
        },
        color,
    )
}

private val leftWays = setOf(LaneWay.SHARP_LEFT, LaneWay.LEFT, LaneWay.SLIGHT_LEFT)
private val rightWays = setOf(LaneWay.SHARP_RIGHT, LaneWay.RIGHT, LaneWay.SLIGHT_RIGHT)

/** Whether an arrow this way is one for [turn]: to the same side, however sharp each of the two says it is. */
private fun LaneWay.isFor(turn: Turn): Boolean = when (turn) {
    Turn.LEFT, Turn.SLIGHT_LEFT, Turn.SHARP_LEFT, Turn.KEEP_LEFT, Turn.EXIT_LEFT -> this in leftWays
    Turn.RIGHT, Turn.SLIGHT_RIGHT, Turn.SHARP_RIGHT, Turn.KEEP_RIGHT, Turn.EXIT_RIGHT -> this in rightWays
    Turn.UTURN -> this == LaneWay.UTURN
    Turn.STRAIGHT -> this == LaneWay.THROUGH
    Turn.ROUNDABOUT, Turn.FERRY, Turn.TRAIN, Turn.CROSSING, Turn.ARRIVE, Turn.UNKNOWN -> false
}

/** Which of [lanes] to use, in words: [choice] where there is one. [string] turns a string resource and its arguments into text. */
internal inline fun laneWords(lanes: List<RouteLane>, choice: LaneChoice?, string: (id: Int, args: List<Any>) -> String): String {
    choice?.let { laneChoiceWords(it, string) }?.let { return it }
    val used = lanes.indices.filter { lanes[it].used }.joinToString { "${it + 1}" }
    return string(R.string.lanes_numbered, listOf(used, lanes.size))
}

/** The same for lanes that lie together: "use the 2 right lanes". Null for a side this app does not know. */
internal inline fun laneChoiceWords(choice: LaneChoice, string: (id: Int, args: List<Any>) -> String): String? {
    val one = choice.count == 1
    val phrase = when (choice.side) {
        LaneChoice.Side.LEFT -> if (one) R.string.lanes_left_one else R.string.lanes_left
        LaneChoice.Side.MIDDLE -> if (one) R.string.lanes_middle_one else R.string.lanes_middle
        LaneChoice.Side.RIGHT -> if (one) R.string.lanes_right_one else R.string.lanes_right
        LaneChoice.Side.UNKNOWN -> return null
    }
    return string(phrase, if (one) emptyList() else listOf(choice.count))
}
