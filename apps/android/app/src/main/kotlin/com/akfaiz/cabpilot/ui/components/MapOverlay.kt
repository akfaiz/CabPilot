package com.akfaiz.cabpilot.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** The size of a floating button on the map: well above the 48 dp touch minimum, because this is read on a dash. */
val OverlayButtonSize = 56.dp
private val IconSize = 28.dp

/** The same in the minimalist layout: a small face in the middle of the least a finger can be asked to hit. */
val SmallOverlayButtonSize = 48.dp
private val SmallOverlayButtonFace = 38.dp
private const val SMALL_GLYPH = 0.72f

/** How far a small button's touch area reaches past its face, on every side. */
val SmallOverlayButtonBleed = (SmallOverlayButtonSize - SmallOverlayButtonFace) / 2

/** Whether what floats over the map is drawn small, as the minimalist layout does. */
val LocalSmallOverlay = staticCompositionLocalOf { false }

private val ManeuverSize = 56.dp

/** How high everything floats over the map: one height, so the shadows agree. */
val OverlayElevation = 6.dp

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
    val container by animateColorAsState(if (emphasized) Cab.colors.accent else Cab.colors.card, tween(200), label = "overlayButtonContainer")
    val ink by animateColorAsState(if (emphasized) Cab.colors.onAccent else Cab.colors.ink, tween(200), label = "overlayButtonContent")
    if (LocalSmallOverlay.current) {
        // The whole touch area takes the press, and the face alone shows it.
        val presses = remember { MutableInteractionSource() }
        Box(
            modifier
                .requiredSize(SmallOverlayButtonSize)
                .clickable(presses, indication = null, role = Role.Button, onClick = onClick)
                .semantics { contentDescription = description },
            contentAlignment = Alignment.Center,
        ) {
            Box(
                Modifier.size(SmallOverlayButtonFace)
                    .face(CabShapes.inner, container, Cab.colors.edge, if (elevated) OverlayElevation else 0.dp)
                    .indication(presses, LocalIndication.current),
                contentAlignment = Alignment.Center,
            ) { Box(Modifier.scale(SMALL_GLYPH)) { content(ink) } }
        }
        return
    }
    Box(
        modifier
            .requiredSize(OverlayButtonSize)
            .face(CabShapes.button, container, Cab.colors.edge, if (elevated) OverlayElevation else 0.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { content(ink) }
}

/** The state pill at the top of the map: a dot in the state's color and its words, never the color alone. The dot breathes while [pulsing] (the app is still trying to connect). */
@Composable
fun StatusChip(words: String, color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    val small = LocalSmallOverlay.current
    Panel(modifier.widthIn(max = 320.dp), shape = if (small) CabShapes.inner else CabShapes.button, elevation = OverlayElevation) {
        Row(
            Modifier.heightIn(min = if (small) 28.dp else 34.dp).padding(horizontal = if (small) 11.dp else 14.dp, vertical = if (small) 4.dp else 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            StatusDot(color, pulsing = pulsing)
            Text(words, style = if (small) CabType.caption else CabType.label, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The time of day in the game, beside the state at the top of the map. Dimmed once it is old. */
@Composable
fun GameClock(minuteOfDay: Int, fresh: Boolean, modifier: Modifier = Modifier) {
    val small = LocalSmallOverlay.current
    val time = stringResource(R.string.game_clock, minuteOfDay / 60, minuteOfDay % 60)
    val description = stringResource(R.string.game_clock_description, time)
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "clockFresh")
    Panel(modifier.clearAndSetSemantics { contentDescription = description }, shape = if (small) CabShapes.inner else CabShapes.button, elevation = OverlayElevation) {
        Row(
            Modifier.heightIn(min = if (small) 28.dp else 34.dp).padding(horizontal = if (small) 11.dp else 14.dp, vertical = if (small) 4.dp else 6.dp).graphicsLayer { alpha = visibility.value },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            MapIcon(R.drawable.ic_schedule, Cab.colors.ink, if (small) 14.dp else 16.dp)
            Text(time, style = TabularNumbers.merge(if (small) CabType.caption else CabType.label), maxLines = 1, softWrap = false)
        }
    }
}

/** The dot of a status: it eases from one state's color to the next, and breathes while [pulsing]. */
@Composable
fun StatusDot(color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    val shown by animateColorAsState(color, tween(300), label = "statusDot")
    // Only while it is asked for: an endless animation asks for every frame, also when nobody looks at its value.
    val breath = if (pulsing) breathing() else null
    Box(modifier.size(10.dp).graphicsLayer { alpha = breath?.value ?: 1f }.background(shown, CircleShape))
}

@Composable
private fun breathing(): State<Float> = rememberInfiniteTransition(label = "statusDotBreath").animateFloat(
    initialValue = 1f,
    targetValue = 0.35f,
    animationSpec = infiniteRepeatable(tween(900, easing = FastOutSlowInEasing), RepeatMode.Reverse),
    label = "statusDotPulse",
)

/** A banner on the map in words: why the truck is not on it or, as a [problem], what went wrong. [action] is what can be done about it. */
@Composable
fun NoticeBanner(words: String, modifier: Modifier = Modifier, problem: Boolean = false, action: (@Composable () -> Unit)? = null) {
    val description = if (problem) stringResource(R.string.problem_description, words) else words
    Panel(modifier.widthIn(max = 420.dp), shape = CabShapes.button, elevation = OverlayElevation) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 11.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                words,
                style = CabType.note,
                color = if (problem) StatusColors.problem else Cab.colors.ink,
                modifier = Modifier.semantics { contentDescription = description },
            )
            action?.invoke()
        }
    }
}

/** One Material icon (Apache 2.0) from the drawables, so every button's picture has the same size and weight. */
@Composable
internal fun MapIcon(@DrawableRes id: Int, color: Color, size: Dp = IconSize) {
    Image(painterResource(id), contentDescription = null, colorFilter = ColorFilter.tint(color), modifier = Modifier.size(size))
}

@Composable
fun CruiseGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_cruise, color, size)

@Composable
fun WarningGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_warning, color, size)

@Composable
fun CargoGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_package, color, size)

@Composable
fun CoachGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_directions_bus, color, size)

@Composable
fun LampGlyph(lamp: Lamp, color: Color, size: Dp = IconSize) = MapIcon(
    when (lamp) {
        Lamp.PARKING_BRAKE -> R.drawable.ic_parking_brake
        Lamp.AIR_PRESSURE -> R.drawable.ic_air_pressure
        Lamp.BRAKES_LOCKED -> R.drawable.ic_warning
        Lamp.OIL_PRESSURE -> R.drawable.ic_oil
        Lamp.WATER_TEMPERATURE -> R.drawable.ic_water_temperature
        Lamp.BATTERY -> R.drawable.ic_battery
        Lamp.ADBLUE -> R.drawable.ic_adblue
    },
    color,
    size,
)

@Composable
fun BlinkerGlyph(toLeft: Boolean, color: Color, size: Dp = IconSize) = MapIcon(if (toLeft) R.drawable.ic_blinker_left else R.drawable.ic_blinker_right, color, size)

@Composable
fun HighBeamGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_high_beam, color, size)

@Composable
fun LowBeamGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_low_beam, color, size)

@Composable
fun ParkingLightsGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_parking_lights, color, size)

@Composable
fun BeaconGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_beacon, color, size)

@Composable
fun DifferentialLockGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_differential_lock, color, size)

@Composable
fun LiftAxleGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_lift_axle, color, size)

/** The ring of a brake's lamp, with room for a figure in it. */
@Composable
fun BrakeRingGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_brake_ring, color, size)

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
    Spacer(
        Modifier.size(32.dp).drawWithCache {
            val w = size.width
            val h = size.height
            // Only turned from frame to frame: the shapes are made once for each size.
            val arrow = Path().apply {
                moveTo(w * 0.5f, 0f)
                lineTo(w * 0.66f, h * 0.34f)
                lineTo(w * 0.34f, h * 0.34f)
                close()
            }
            val letter = Path().apply {
                moveTo(w * 0.33f, h * 0.96f)
                lineTo(w * 0.33f, h * 0.48f)
                lineTo(w * 0.67f, h * 0.96f)
                lineTo(w * 0.67f, h * 0.48f)
            }
            val letterLine = Stroke(width = 2.5.dp.toPx())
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
            val faint = color.copy(alpha = 0.45f)
            onDrawBehind {
                val turned = bearing()
                // How far the camera is from north-up, either way round.
                if (Display.isNorth(turned)) {
                    drawPath(arrow, NorthRed)
                    drawPath(letter, color, style = letterLine)
                } else {
                    rotate(-turned) {
                        drawPath(north, NorthRed)
                        drawPath(south, faint)
                    }
                }
            }
        },
    )
}

/** A folded map: "choose a map". */
@Composable
fun MapsGlyph(color: Color) = MapIcon(R.drawable.ic_map, color)

/** A magnifying glass: "find a place to drive to". */
@Composable
fun SearchGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_search, color, size)

/** A fuel pump: a gas station. */
@Composable
fun FuelGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_local_gas_station, color, size)

/** What the truck runs on: a bolt for an electric one, else a fuel pump. */
@Composable
fun EnergyGlyph(electric: Boolean, color: Color, size: Dp = IconSize) = if (electric) MapIcon(R.drawable.ic_bolt, color, size) else FuelGlyph(color, size)

/** A traffic light with its three lamps, none of them lit: the game does not say which one is. */
@Composable
fun TrafficLightGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_traffic_light, color, size)

/** A bed: a place to park and sleep. */
@Composable
fun RestGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_hotel, color, size)

/** A P in a square, as in the game: the mandatory break from driving. */
@Composable
fun BreakGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_break, color, size)

/** An arrow going round: "ask again". */
@Composable
fun RefreshGlyph(color: Color) = MapIcon(R.drawable.ic_refresh, color, 24.dp)

/** A tick: the one that is chosen. */
@Composable
fun CheckGlyph(color: Color, size: Dp = 24.dp) = MapIcon(R.drawable.ic_check, color, size)

/** A wrench: a repair service. */
@Composable
fun RepairGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_build, color, size)

/** A hall with a wide door: a garage. */
@Composable
fun GarageGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_garage, color, size)

/** A map pin: a place with no picture of its own. */
@Composable
fun PlaceGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_place, color, size)

/** The picture of a kind of stop, or of a place that is none. */
@Composable
fun StopGlyph(kind: StopKind?, color: Color, size: Dp = IconSize) = when (kind) {
    StopKind.FUEL -> FuelGlyph(color, size)
    StopKind.REST -> RestGlyph(color, size)
    StopKind.REPAIR -> RepairGlyph(color, size)
    StopKind.GARAGE -> GarageGlyph(color, size)
    null -> PlaceGlyph(color, size)
}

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
fun SettingsGlyph(color: Color, size: Dp = IconSize) = MapIcon(R.drawable.ic_tune, color, size)

/** An arrow turned the way the next maneuver turns: up is straight on, right is a right turn. */
@Composable
fun ManeuverGlyph(turn: Turn?, exit: Int, color: Color, size: Dp = ManeuverSize) {
    if (turn == Turn.ROUNDABOUT) {
        RoundaboutGlyph(exit, color, size)
        return
    }
    if (turn?.boards == true) {
        MapIcon(if (turn == Turn.TRAIN) R.drawable.ic_train else R.drawable.ic_ferry, color, size)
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
        Turn.ROUNDABOUT, Turn.FERRY, Turn.TRAIN, Turn.CROSSING, Turn.KEEP_LEFT, Turn.KEEP_RIGHT, Turn.STRAIGHT, null -> 0f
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

/** A loudspeaker; crossed out when the voice is off. */
@Composable
fun VoiceGlyph(on: Boolean, color: Color) = MapIcon(if (on) R.drawable.ic_volume_up else R.drawable.ic_volume_off, color)

/** A cross: "clear". */
@Composable
fun CloseGlyph(color: Color) = MapIcon(R.drawable.ic_close, color, 24.dp)

/** The button box: a grid of buttons. */
@Composable
fun ButtonBoxGlyph(color: Color) = MapIcon(R.drawable.ic_grid_view, color)

/** "Put these in order". */
@Composable
fun EditGlyph(color: Color) = MapIcon(R.drawable.ic_edit, color, 24.dp)

@Composable
fun AddGlyph(color: Color) = MapIcon(R.drawable.ic_add, color, 24.dp)
