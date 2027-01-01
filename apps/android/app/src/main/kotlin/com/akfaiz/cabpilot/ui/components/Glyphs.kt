package com.akfaiz.cabpilot.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.ui.theme.Cab

private val IconSize = 28.dp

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

/**
 * Where north is on the map as it is shown: a needle whose red half points there, or, with north at the top, a red
 * arrow over an "N". [bearing] is the camera's, in degrees clockwise from north; it is read while drawing, so a
 * turning map redraws the needle without recomposing the screen.
 */
@Composable
fun CompassGlyph(bearing: () -> Float, color: Color) {
    val red = NorthRed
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
                    drawPath(arrow, red)
                    drawPath(letter, color, style = letterLine)
                } else {
                    rotate(-turned) {
                        drawPath(north, red)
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

/** Whether there is a newer version of the app or of the open map, which Settings leads to. */
val LocalUpdateOffered = staticCompositionLocalOf { false }

/** Three sliders: "settings". A dot at their corner says that a newer version of the app or of the open map waits there. */
@Composable
fun SettingsGlyph(color: Color, size: Dp = IconSize) {
    Box {
        MapIcon(R.drawable.ic_tune, color, size)
        if (LocalUpdateOffered.current) Box(Modifier.align(Alignment.TopEnd).size(9.dp).background(Cab.colors.accent, CircleShape))
    }
}

/** What a button to Settings says to a screen reader. */
@Composable
fun settingsWords(): String = stringResource(if (LocalUpdateOffered.current) R.string.settings_title_update else R.string.settings_title)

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
