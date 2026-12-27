package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

private val ManeuverSize = 56.dp

/** An arrow turned the way the next maneuver turns: up is straight on, right is a right turn. One that is not known is a dot, which points nowhere. */
@Composable
fun ManeuverGlyph(turn: Turn, exit: Int, color: Color, size: Dp = ManeuverSize) {
    if (turn == Turn.ROUNDABOUT) {
        RoundaboutGlyph(exit, color, size)
        return
    }
    if (turn.boards) {
        MapIcon(if (turn == Turn.TRAIN) R.drawable.ic_train else R.drawable.ic_ferry, color, size)
        return
    }
    if (turn == Turn.KEEP_LEFT || turn == Turn.KEEP_RIGHT) {
        ForkGlyph(right = turn == Turn.KEEP_RIGHT, color, size)
        return
    }
    if (turn == Turn.EXIT_LEFT || turn == Turn.EXIT_RIGHT) {
        ExitGlyph(right = turn == Turn.EXIT_RIGHT, color, size)
        return
    }
    if (turn == Turn.UNKNOWN) {
        Canvas(Modifier.size(size)) { drawCircle(color, radius = this.size.width * 0.2f) }
        return
    }
    val degrees = when (turn) {
        Turn.RIGHT -> 90f
        Turn.LEFT -> -90f
        Turn.SLIGHT_RIGHT -> 45f
        Turn.SLIGHT_LEFT -> -45f
        Turn.SHARP_RIGHT -> 135f
        Turn.SHARP_LEFT -> -135f
        Turn.UTURN -> 180f
        Turn.ROUNDABOUT, Turn.FERRY, Turn.TRAIN, Turn.CROSSING, Turn.KEEP_LEFT, Turn.KEEP_RIGHT, Turn.EXIT_LEFT, Turn.EXIT_RIGHT, Turn.STRAIGHT, Turn.ARRIVE, Turn.UNKNOWN -> 0f
    }
    Canvas(Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        rotate(degrees) {
            val arrow = Path().apply {
                moveTo(w * 0.5f, h * 0.08f)
                lineTo(w * 0.85f, h * 0.5f)
                lineTo(w * 0.6f, h * 0.5f)
                lineTo(w * 0.6f, h * 0.92f)
                lineTo(w * 0.4f, h * 0.92f)
                lineTo(w * 0.4f, h * 0.5f)
                lineTo(w * 0.15f, h * 0.5f)
                close()
            }
            drawPath(arrow, color)
        }
    }
}

/** The road parting in two: the side to take drawn solid with an arrowhead, the other faint. */
@Composable
private fun ForkGlyph(right: Boolean, color: Color, size: Dp) {
    Canvas(Modifier.size(size)) {
        val w = this.size.width
        val stroke = w * 0.13f
        val split = Offset(w * 0.5f, w * 0.6f)
        // Mirrored for the left side: the drawing is of the right one.
        scale(if (right) 1f else -1f, 1f) {
            drawLine(color.copy(alpha = 0.3f), split, Offset(w * 0.2f, w * 0.14f), strokeWidth = stroke, cap = StrokeCap.Round)
            drawLine(color, Offset(w * 0.5f, w * 0.94f), split, strokeWidth = stroke, cap = StrokeCap.Round)
            drawLine(color, split, Offset(w * 0.72f, w * 0.27f), strokeWidth = stroke, cap = StrokeCap.Round)
            val head = Path().apply {
                moveTo(w * 0.86f, w * 0.05f)
                lineTo(w * 0.88f, w * 0.42f)
                lineTo(w * 0.57f, w * 0.22f)
                close()
            }
            drawPath(head, color)
        }
    }
}

/** The main road going straight on, faint, and the way off it beside, solid with an arrowhead. */
@Composable
private fun ExitGlyph(right: Boolean, color: Color, size: Dp) {
    Canvas(Modifier.size(size)) {
        val w = this.size.width
        val stroke = w * 0.13f
        val leaves = Offset(w * 0.32f, w * 0.66f)
        // Mirrored for the left side: the drawing is of the right one.
        scale(if (right) 1f else -1f, 1f) {
            drawLine(color.copy(alpha = 0.3f), leaves, Offset(w * 0.32f, w * 0.1f), strokeWidth = stroke, cap = StrokeCap.Round)
            drawLine(color, Offset(w * 0.32f, w * 0.94f), leaves, strokeWidth = stroke, cap = StrokeCap.Round)
            drawLine(color, leaves, Offset(w * 0.68f, w * 0.38f), strokeWidth = stroke, cap = StrokeCap.Round)
            val head = Path().apply {
                moveTo(w * 0.93f, w * 0.18f)
                lineTo(w * 0.84f, w * 0.56f)
                lineTo(w * 0.55f, w * 0.18f)
                close()
            }
            drawPath(head, color)
        }
    }
}

/**
 * A ring with the way in underneath and the number of the exit to take inside. The route does not say which way that
 * exit points, so no arrow is drawn out of the ring. [exit] is 0 when the PC does not know it.
 */
@Composable
private fun RoundaboutGlyph(exit: Int, color: Color, size: Dp) {
    Box(Modifier.size(size)) {
        Canvas(Modifier.size(size)) {
            val w = this.size.width
            drawCircle(color, radius = w * 0.36f, center = Offset(w * 0.5f, w * 0.42f), style = Stroke(w * 0.09f))
            drawLine(color, Offset(w * 0.5f, w * 0.98f), Offset(w * 0.5f, w * 0.78f), strokeWidth = w * 0.11f)
        }
        if (exit > 0) {
            // As tall as twice the ring's center, so the number sits in the ring. Sized in dp: it is part of the picture.
            Box(Modifier.size(size, size * 0.84f).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
                Text(
                    exit.toString(),
                    style = TabularNumbers.copy(fontSize = with(LocalDensity.current) { (size * (24f / 56f)).toSp() }, fontWeight = FontWeight.Bold),
                    color = color,
                    maxLines = 1,
                )
            }
        }
    }
}
