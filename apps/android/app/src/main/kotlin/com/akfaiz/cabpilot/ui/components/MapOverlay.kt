package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import kotlin.math.abs
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** The size of a floating button on the map: well above the 48 dp touch minimum, because this is read on a dash. */
private val ButtonSize = 52.dp

/** The corners of everything that floats over the map. */
val OverlayShape = RoundedCornerShape(12.dp)

/** A button floating over the map. [description] is what a screen reader says; [emphasized] fills it, for "on". */
@Composable
fun OverlayButton(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    emphasized: Boolean = false,
    elevated: Boolean = true,
    content: @Composable (Color) -> Unit,
) {
    val container by animateColorAsState(
        if (emphasized) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surface,
        tween(200),
        label = "overlayButtonContainer",
    )
    val contentColor by animateColorAsState(
        if (emphasized) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
        tween(200),
        label = "overlayButtonContent",
    )
    // The surface itself takes the press, so the ripple is clipped to its corners.
    Surface(
        onClick = onClick,
        shape = OverlayShape,
        color = container,
        contentColor = contentColor,
        shadowElevation = if (elevated) 6.dp else 0.dp,
        modifier = modifier.size(ButtonSize).semantics { contentDescription = description; role = Role.Button },
    ) {
        Box(Modifier.size(ButtonSize), contentAlignment = Alignment.Center) { content(contentColor) }
    }
}

/** The state pill at the top of the map: a dot in the state's color and its words, never the color alone. The dot breathes while [pulsing] (the app is still trying to connect). */
@Composable
fun StatusChip(words: String, color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    Surface(shape = OverlayShape, color = MaterialTheme.colorScheme.surface, shadowElevation = 6.dp, modifier = modifier.widthIn(max = 320.dp)) {
        Row(Modifier.heightIn(min = ButtonSize).padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            StatusDot(color, pulsing = pulsing)
            Spacer(Modifier.width(10.dp))
            Text(words, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The dot of a status: it eases from one state's color to the next, and breathes while [pulsing]. */
@Composable
fun StatusDot(color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    val shown by animateColorAsState(color, tween(300), label = "statusDot")
    val breath = rememberInfiniteTransition(label = "statusDotBreath")
    val pulse by breath.animateFloat(
        initialValue = 1f,
        targetValue = 0.35f,
        animationSpec = infiniteRepeatable(tween(900, easing = FastOutSlowInEasing), RepeatMode.Reverse),
        label = "statusDotPulse",
    )
    Box(modifier.size(10.dp).alpha(if (pulsing) pulse else 1f).background(shown, CircleShape))
}

/** A banner under the status chip that says why the truck is not on the map. */
@Composable
fun NoticeBanner(words: String, modifier: Modifier = Modifier) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceVariant,
        shadowElevation = 4.dp,
        modifier = modifier.widthIn(max = 420.dp),
    ) {
        Text(
            words,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
        )
    }
}

/** A ring with a dot: "go back to the truck". */
@Composable
fun RecenterGlyph(color: Color) {
    Canvas(Modifier.size(26.dp)) {
        val center = Offset(size.width / 2, size.height / 2)
        drawCircle(color, radius = size.minDimension * 0.18f)
        drawCircle(color, radius = size.minDimension * 0.4f, style = Stroke(width = 3.dp.toPx()))
        for ((dx, dy) in listOf(0f to -1f, 0f to 1f, -1f to 0f, 1f to 0f)) {
            drawLine(color, center + Offset(dx, dy) * size.minDimension * 0.4f, center + Offset(dx, dy) * size.minDimension * 0.5f, strokeWidth = 3.dp.toPx())
        }
    }
}

private val NorthRed = Color(0xFFD64541)

/**
 * Where north is on the map as it is shown: a needle whose red half points there, or, with north at the top, a red
 * arrow over an "N". [bearing] is the camera's, in degrees clockwise from north; it is read while drawing, so a
 * turning map redraws the needle without recomposing the screen.
 */
@Composable
fun CompassGlyph(bearing: () -> Float, color: Color) {
    Canvas(Modifier.size(28.dp)) {
        val w = size.width
        val h = size.height
        val turned = bearing()
        // How far the camera is from north-up, either way round.
        if (abs((turned % 360f + 540f) % 360f - 180f) < 1f) {
            val arrow = Path().apply {
                moveTo(w * 0.5f, 0f)
                lineTo(w * 0.66f, h * 0.34f)
                lineTo(w * 0.34f, h * 0.34f)
                close()
            }
            drawPath(arrow, NorthRed)
            val letter = Path().apply {
                moveTo(w * 0.33f, h * 0.96f)
                lineTo(w * 0.33f, h * 0.48f)
                lineTo(w * 0.67f, h * 0.96f)
                lineTo(w * 0.67f, h * 0.48f)
            }
            drawPath(letter, color, style = Stroke(width = 2.5.dp.toPx()))
            return@Canvas
        }
        rotate(-turned) {
            val north = Path().apply {
                moveTo(w * 0.5f, 0f)
                lineTo(w * 0.7f, h * 0.5f)
                lineTo(w * 0.3f, h * 0.5f)
                close()
            }
            val south = Path().apply {
                moveTo(w * 0.5f, h)
                lineTo(w * 0.7f, h * 0.5f)
                lineTo(w * 0.3f, h * 0.5f)
                close()
            }
            drawPath(north, NorthRed)
            drawPath(south, color.copy(alpha = 0.3f))
        }
    }
}

/** A folded map: "open the map library". */
@Composable
fun MapsGlyph(color: Color) {
    Canvas(Modifier.size(26.dp)) {
        val w = size.width
        val h = size.height
        val sheet = Path().apply {
            moveTo(w * 0.08f, h * 0.2f)
            lineTo(w * 0.36f, h * 0.1f)
            lineTo(w * 0.64f, h * 0.2f)
            lineTo(w * 0.92f, h * 0.1f)
            lineTo(w * 0.92f, h * 0.8f)
            lineTo(w * 0.64f, h * 0.9f)
            lineTo(w * 0.36f, h * 0.8f)
            lineTo(w * 0.08f, h * 0.9f)
            close()
        }
        drawPath(sheet, color, style = Stroke(width = 2.dp.toPx()))
        drawLine(color, Offset(w * 0.36f, h * 0.1f), Offset(w * 0.36f, h * 0.8f), strokeWidth = 2.dp.toPx())
        drawLine(color, Offset(w * 0.64f, h * 0.2f), Offset(w * 0.64f, h * 0.9f), strokeWidth = 2.dp.toPx())
    }
}

/** Three sliders: "settings". */
@Composable
fun SettingsGlyph(color: Color) {
    Canvas(Modifier.size(26.dp)) {
        val w = size.width
        val h = size.height
        val stroke = 2.5.dp.toPx()
        for ((row, knob) in listOf(0.22f to 0.7f, 0.5f to 0.3f, 0.78f to 0.6f)) {
            drawLine(color, Offset(w * 0.08f, h * row), Offset(w * 0.92f, h * row), strokeWidth = stroke)
            drawCircle(color, radius = 3.8.dp.toPx(), center = Offset(w * knob, h * row))
        }
    }
}

/** An arrow turned the way the next maneuver turns: up is straight on, right is a right turn. */
@Composable
fun ManeuverGlyph(turn: Turn?, color: Color) {
    val degrees = when (turn) {
        Turn.RIGHT -> 90f
        Turn.LEFT -> -90f
        Turn.SLIGHT_RIGHT -> 45f
        Turn.SLIGHT_LEFT -> -45f
        Turn.SHARP_RIGHT -> 135f
        Turn.SHARP_LEFT -> -135f
        Turn.UTURN -> 180f
        Turn.ROUNDABOUT, null -> 0f
    }
    Canvas(Modifier.size(40.dp)) {
        val w = size.width
        val h = size.height
        if (turn == Turn.ROUNDABOUT) {
            // A ring with the way in underneath and an arrow out of the top.
            drawCircle(color, radius = w * 0.26f, center = Offset(w * 0.5f, h * 0.42f), style = Stroke(w * 0.09f))
            drawLine(color, Offset(w * 0.5f, h * 0.95f), Offset(w * 0.5f, h * 0.68f), strokeWidth = w * 0.09f)
            val head = Path().apply {
                moveTo(w * 0.5f, h * 0.04f)
                lineTo(w * 0.68f, h * 0.24f)
                lineTo(w * 0.32f, h * 0.24f)
                close()
            }
            drawPath(head, color)
            return@Canvas
        }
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

/** A loudspeaker; crossed out when the voice is off. */
@Composable
fun VoiceGlyph(on: Boolean, color: Color) {
    Canvas(Modifier.size(26.dp)) {
        val w = size.width
        val h = size.height
        val body = Path().apply {
            moveTo(w * 0.1f, h * 0.38f)
            lineTo(w * 0.32f, h * 0.38f)
            lineTo(w * 0.58f, h * 0.18f)
            lineTo(w * 0.58f, h * 0.82f)
            lineTo(w * 0.32f, h * 0.62f)
            lineTo(w * 0.1f, h * 0.62f)
            close()
        }
        drawPath(body, color)
        if (on) {
            drawArc(color, -40f, 80f, false, Offset(w * 0.5f, h * 0.3f), androidx.compose.ui.geometry.Size(w * 0.4f, h * 0.4f), style = Stroke(2.dp.toPx()))
        } else {
            drawLine(color, Offset(w * 0.68f, h * 0.35f), Offset(w * 0.92f, h * 0.65f), strokeWidth = 2.5.dp.toPx())
            drawLine(color, Offset(w * 0.92f, h * 0.35f), Offset(w * 0.68f, h * 0.65f), strokeWidth = 2.5.dp.toPx())
        }
    }
}

/** A cross: "clear". */
@Composable
fun CloseGlyph(color: Color) {
    Canvas(Modifier.size(18.dp)) {
        drawLine(color, Offset(0f, 0f), Offset(size.width, size.height), strokeWidth = 2.5.dp.toPx())
        drawLine(color, Offset(size.width, 0f), Offset(0f, size.height), strokeWidth = 2.5.dp.toPx())
    }
}

/** A crescent while the screen is light, a sun while it is dark: what a press changes to. */
@Composable
fun ThemeGlyph(dark: Boolean, color: Color) {
    Canvas(Modifier.size(24.dp)) {
        val w = size.width
        val stroke = 2.dp.toPx()
        if (dark) {
            drawCircle(color, radius = w * 0.2f, style = Stroke(stroke))
            for (i in 0 until 8) {
                rotate(i * 45f) { drawLine(color, Offset(w * 0.5f, w * 0.04f), Offset(w * 0.5f, w * 0.16f), strokeWidth = stroke) }
            }
        } else {
            val moon = Path().apply {
                moveTo(w * 0.52f, w * 0.1f)
                cubicTo(w * 0.24f, w * 0.14f, w * 0.06f, w * 0.38f, w * 0.12f, w * 0.62f)
                cubicTo(w * 0.2f, w * 0.92f, w * 0.68f, w * 1.0f, w * 0.9f, w * 0.6f)
                cubicTo(w * 0.62f, w * 0.72f, w * 0.34f, w * 0.44f, w * 0.52f, w * 0.1f)
                close()
            }
            drawPath(moon, color, style = Stroke(stroke))
        }
    }
}
