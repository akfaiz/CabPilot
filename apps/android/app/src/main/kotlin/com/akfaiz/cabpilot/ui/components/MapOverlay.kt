package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.res.stringResource
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.duration

/** The size of a floating button on the map: well above the 48 dp touch minimum, because this is read on a dash. */
private val ButtonSize = 56.dp

/** A round button floating over the map, as in a navigation app. [description] is what a screen reader says. */
@Composable
fun OverlayButton(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    emphasized: Boolean = false,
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
    // The surface itself takes the press, so the ripple is clipped round, not a square over the corners.
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = container,
        contentColor = contentColor,
        shadowElevation = 6.dp,
        modifier = modifier.size(ButtonSize).semantics { contentDescription = description; role = Role.Button },
    ) {
        Box(Modifier.size(ButtonSize), contentAlignment = Alignment.Center) { content(contentColor) }
    }
}

/** The state line at the top of the map: a dot in the state's color and its words, never the color alone. The dot breathes while [pulsing] (the app is still trying to connect). */
@Composable
fun StatusChip(words: String, color: Color, modifier: Modifier = Modifier, detail: String? = null, pulsing: Boolean = false) {
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surface,
        shadowElevation = 6.dp,
        modifier = modifier.widthIn(max = 420.dp),
    ) {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            StatusDot(color, pulsing = pulsing)
            Spacer(Modifier.width(10.dp))
            Column {
                Text(words, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (detail != null) {
                    Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** The dot of a status: it eases from one state's color to the next, and breathes while [pulsing]. */
@Composable
fun StatusDot(color: Color, pulsing: Boolean = false, modifier: Modifier = Modifier) {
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

/** Speed, gear and heading in one card at the bottom of the map. Old values are dimmed so a frozen number never looks current. */
@Composable
fun SpeedCard(
    speed: String,
    speedUnit: String,
    gear: String,
    gearUnit: String,
    heading: String,
    headingUnit: String,
    fresh: Boolean,
    description: String,
    modifier: Modifier = Modifier,
) {
    val visibility by animateFloatAsState(if (fresh) 1f else 0.6f, tween(300), label = "speedCardFresh")
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surface,
        shadowElevation = 8.dp,
        modifier = modifier.alpha(visibility).semantics(mergeDescendants = true) { contentDescription = description },
    ) {
        Row(Modifier.padding(horizontal = 20.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(20.dp)) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(speed, fontSize = 48.sp, fontWeight = FontWeight.SemiBold, style = TabularNumbers, maxLines = 1, softWrap = false, textAlign = TextAlign.Center)
                Text(speedUnit, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Small(gear, gearUnit)
            Small(heading, headingUnit)
        }
    }
}

@Composable
private fun Small(value: String, unit: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(value, fontSize = 22.sp, fontWeight = FontWeight.SemiBold, style = TabularNumbers, maxLines = 1, softWrap = false)
        Text(unit, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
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

/** A navigation arrow: solid when the map turns with the truck, outlined inside a ring when north stays up. */
@Composable
fun OrientationGlyph(headingUp: Boolean, color: Color) {
    Canvas(Modifier.size(26.dp)) {
        val w = size.width
        val h = size.height
        val arrow = Path().apply {
            moveTo(w * 0.5f, h * 0.12f)
            lineTo(w * 0.8f, h * 0.84f)
            lineTo(w * 0.5f, h * 0.66f)
            lineTo(w * 0.2f, h * 0.84f)
            close()
        }
        if (headingUp) {
            drawPath(arrow, color)
        } else {
            drawCircle(color, radius = size.minDimension * 0.5f - 1.5.dp.toPx(), style = Stroke(width = 2.dp.toPx()))
            drawPath(arrow, color, style = Stroke(width = 2.5.dp.toPx()))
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

/**
 * The CabPilot route in one card: where it leads, how far and how long. The numbers are those of the PC's own
 * route (not the game's GPS); before the truck's progress is known the planned length stands, said so. A point
 * the player chose can be cleared; the job's destination goes away with the job.
 */
@Composable
fun RouteCard(route: RouteOnMap, turn: Guidance?, onClear: () -> Unit, modifier: Modifier = Modifier) {
    val title = stringResource(
        when (route.source) {
            DestinationSource.JOB -> R.string.nav_title_job
            DestinationSource.USER -> R.string.nav_title_user
            else -> R.string.nav_title_unknown
        },
    )
    val progress = route.progress
    val distance = progress?.remainingDistanceM ?: route.lengthM
    val time = progress?.remainingTimeS ?: route.timeS
    val amounts = if (distance != null && time != null) {
        stringResource(R.string.nav_summary, distanceWords(distance), durationWords(time))
    } else {
        null
    }
    val note = when {
        progress?.arrived == true -> stringResource(R.string.nav_arrived)
        progress != null && progress.offRouteM > 40f -> stringResource(R.string.nav_off_route)
        progress == null && amounts != null -> stringResource(R.string.nav_planned)
        else -> null
    }
    val place = route.label ?: title
    val description = if (distance != null && time != null) {
        stringResource(R.string.nav_summary_description, place, distanceWords(distance), durationWords(time))
    } else {
        place
    }
    val clearWords = stringResource(R.string.nav_clear_description)
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surface,
        shadowElevation = 8.dp,
        modifier = modifier.widthIn(max = 460.dp).semantics(mergeDescendants = true) { contentDescription = description },
    ) {
        Row(Modifier.padding(start = 20.dp, top = 12.dp, bottom = 12.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f, fill = false)) {
                turn?.let { guidance ->
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(bottom = 6.dp)) {
                        ManeuverGlyph(guidance.turn, MaterialTheme.colorScheme.primary)
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text(
                                maneuverWords(guidance.turn, guidance.exit),
                                style = MaterialTheme.typography.titleLarge,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                            )
                            Text(
                                stringResource(R.string.nav_in_distance, distanceWords(guidance.distanceToManeuverM.toFloat())),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                            )
                        }
                    }
                }
                Text(title, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                route.label?.let { label ->
                    Text(label, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (amounts != null) {
                    Text(amounts, fontSize = 26.sp, fontWeight = FontWeight.SemiBold, style = TabularNumbers, maxLines = 1, softWrap = false)
                }
                if (note != null) {
                    Text(note.trim(), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                }
            }
            if (route.source == DestinationSource.USER) {
                Spacer(Modifier.width(12.dp))
                Surface(
                    onClick = onClear,
                    shape = CircleShape,
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier.size(48.dp).semantics { contentDescription = clearWords; role = Role.Button },
                ) {
                    Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                        val ink = MaterialTheme.colorScheme.onSurfaceVariant
                        Canvas(Modifier.size(18.dp)) {
                            drawLine(ink, Offset(0f, 0f), Offset(size.width, size.height), strokeWidth = 2.5.dp.toPx())
                            drawLine(ink, Offset(size.width, 0f), Offset(0f, size.height), strokeWidth = 2.5.dp.toPx())
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun distanceWords(meters: Float): String {
    val text = Display.distance(meters)
    return stringResource(if (text.kilometres) R.string.nav_distance_km else R.string.nav_distance_m, text.value)
}

@Composable
private fun durationWords(seconds: Float): String {
    val text = Display.duration(seconds)
    return if (text.hours > 0) stringResource(R.string.nav_time_h_min, text.hours, text.minutes) else stringResource(R.string.nav_time_min, text.minutes)
}

@Composable
private fun maneuverWords(turn: Turn?, exit: Int): String {
    if (turn == Turn.ROUNDABOUT && exit > 0) return stringResource(R.string.nav_maneuver_roundabout_exit, exit)
    return maneuverWordsOf(turn)
}

@Composable
private fun maneuverWordsOf(turn: Turn?): String = stringResource(
    when (turn) {
        Turn.LEFT -> R.string.nav_maneuver_left
        Turn.RIGHT -> R.string.nav_maneuver_right
        Turn.SLIGHT_LEFT -> R.string.nav_maneuver_slight_left
        Turn.SLIGHT_RIGHT -> R.string.nav_maneuver_slight_right
        Turn.SHARP_LEFT -> R.string.nav_maneuver_sharp_left
        Turn.SHARP_RIGHT -> R.string.nav_maneuver_sharp_right
        Turn.UTURN -> R.string.nav_maneuver_uturn
        Turn.ROUNDABOUT -> R.string.nav_maneuver_roundabout
        null -> R.string.nav_maneuver_arrive
    },
)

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
