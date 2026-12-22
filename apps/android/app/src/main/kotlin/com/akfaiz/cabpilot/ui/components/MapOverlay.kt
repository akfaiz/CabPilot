package com.akfaiz.cabpilot.ui.components

import androidx.annotation.DrawableRes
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
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.presentation.Display
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** The size of a floating button on the map: well above the 48 dp touch minimum, because this is read on a dash. */
private val ButtonSize = 56.dp
private val IconSize = 28.dp
private val ManeuverSize = 56.dp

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
        modifier = modifier.requiredSize(ButtonSize).semantics { contentDescription = description; role = Role.Button },
    ) {
        Box(Modifier.size(ButtonSize), contentAlignment = Alignment.Center) { content(contentColor) }
    }
}

/** The state pill at the top of the map: a dot in the state's color and its words, never the color alone. The dot breathes while [pulsing] (the app is still trying to connect). A [compact] one is small, for a state that asks nothing of the player. */
@Composable
fun StatusChip(words: String, color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false, compact: Boolean = false) {
    Surface(shape = OverlayShape, color = MaterialTheme.colorScheme.surface, shadowElevation = 6.dp, modifier = modifier.widthIn(max = 320.dp)) {
        Row(Modifier.heightIn(min = if (compact) 32.dp else ButtonSize).padding(horizontal = if (compact) 12.dp else 16.dp, vertical = if (compact) 4.dp else 8.dp), verticalAlignment = Alignment.CenterVertically) {
            StatusDot(color, pulsing = pulsing)
            Spacer(Modifier.width(10.dp))
            Text(words, style = if (compact) MaterialTheme.typography.labelLarge else MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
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

/** One Material icon (Apache 2.0) from the drawables, so every button's picture has the same size and weight. */
@Composable
private fun MapIcon(@DrawableRes id: Int, color: Color, size: Dp = IconSize) {
    Icon(painterResource(id), contentDescription = null, tint = color, modifier = Modifier.size(size))
}

/** "Go back to the truck". */
@Composable
fun RecenterGlyph(color: Color) = MapIcon(R.drawable.ic_my_location, color)

private val NorthRed = Color(0xFFD64541)

/**
 * Where north is on the map as it is shown: a needle whose red half points there, or, with north at the top, a red
 * arrow over an "N". [bearing] is the camera's, in degrees clockwise from north; it is read while drawing, so a
 * turning map redraws the needle without recomposing the screen.
 */
@Composable
fun CompassGlyph(bearing: () -> Float, color: Color) {
    Canvas(Modifier.size(32.dp)) {
        val w = size.width
        val h = size.height
        val turned = bearing()
        // How far the camera is from north-up, either way round.
        if (Display.isNorth(turned)) {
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
                lineTo(w * 0.74f, h * 0.5f)
                lineTo(w * 0.26f, h * 0.5f)
                close()
            }
            val south = Path().apply {
                moveTo(w * 0.5f, h)
                lineTo(w * 0.74f, h * 0.5f)
                lineTo(w * 0.26f, h * 0.5f)
                close()
            }
            drawPath(north, NorthRed)
            drawPath(south, color.copy(alpha = 0.45f))
        }
    }
}

/** A folded map: "open the map library". */
@Composable
fun MapsGlyph(color: Color) = MapIcon(R.drawable.ic_map, color)

/** A magnifying glass: "find a place to drive to". */
@Composable
fun SearchGlyph(color: Color) = MapIcon(R.drawable.ic_search, color)

/** A fuel pump: a gas station. */
@Composable
fun FuelGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_local_gas_station, color, size)

/** A bed: a place to park and sleep. */
@Composable
fun RestGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_hotel, color, size)

/** A wrench: a repair service. */
@Composable
fun RepairGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_build, color, size)

/** A diamond sign with an arrow: "lead me here". */
@Composable
fun DirectionsGlyph(color: Color, size: Dp = 20.dp) = MapIcon(R.drawable.ic_directions, color, size)

/** An arrow back: the place before this one. */
@Composable
fun PreviousGlyph(color: Color) = MapIcon(R.drawable.ic_chevron_left, color, 24.dp)

/** An arrow on: the place after this one. */
@Composable
fun NextGlyph(color: Color) = MapIcon(R.drawable.ic_chevron_right, color, 24.dp)

/** Three sliders: "settings". */
@Composable
fun SettingsGlyph(color: Color) = MapIcon(R.drawable.ic_tune, color)

/** An arrow turned the way the next maneuver turns: up is straight on, right is a right turn. */
@Composable
fun ManeuverGlyph(turn: Turn?, exit: Int, color: Color, size: Dp = ManeuverSize) {
    if (turn == Turn.ROUNDABOUT) {
        RoundaboutGlyph(exit, color, size)
        return
    }
    if (turn == Turn.FERRY) {
        MapIcon(R.drawable.ic_ferry, color, size)
        return
    }
    if (turn == Turn.KEEP_LEFT || turn == Turn.KEEP_RIGHT) {
        ForkGlyph(right = turn == Turn.KEEP_RIGHT, color, size)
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
        Turn.ROUNDABOUT, Turn.FERRY, Turn.KEEP_LEFT, Turn.KEEP_RIGHT, null -> 0f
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
                Text(exit.toString(), fontSize = with(LocalDensity.current) { (size * (24f / 56f)).toSp() }, fontWeight = FontWeight.Bold, color = color, style = TabularNumbers, maxLines = 1)
            }
        }
    }
}

/** A loudspeaker; crossed out when the voice is off. */
@Composable
fun VoiceGlyph(on: Boolean, color: Color) = MapIcon(if (on) R.drawable.ic_volume_up else R.drawable.ic_volume_off, color)

/** A cross: "clear". */
@Composable
fun CloseGlyph(color: Color) = MapIcon(R.drawable.ic_close, color, 24.dp)
