package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Blinker
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.Signals
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.DashboardRed

/*
 * The lamps of the dashboard, in one bar as on a truck: a blinker at each end, and between them the lights, the brakes,
 * the axles and the warnings. Each keeps its place and is dark while off, so nothing moves when one is lit. Their colors
 * are those of a real dashboard. One the game does not tell of is not there.
 */

private val SignalGreen = Color(0xFF3BE07C)
private val BeamBlue = Color(0xFF5AA2FF)
private val LampAmber = Color(0xFFFFB02E)
private val DarkOnScreen = Color(0xFF343D47)
private val DarkOnBlack = Color(0xFF4B4D50)
private val DarkOnSign = Color(0xFF41484C)
/** On black glass a lamp that is off is hardly seen, as the segments. */
private val DarkOnGlass = Color(0xFF1F2D30)
private val Plate = Color(0xFF111213)

private val LampLargest = 32.dp
private val LampLeast = 8.dp

/** Shares of a lamp's size: the room between two, a blinker, and the edge of the plate the bar stands on. */
private const val GAP = 0.36f
private const val BLINKER = 1.25f
private const val PLATE_SIDE = 0.5f
private const val PLATE_HEIGHT = 1.75f

/** A place in the bar: [lit] is null while the lamp is dark, and [description] while there is nothing to say of it. */
private class Telltale(val lit: Color?, val description: String?, val size: Float = 1f, val glyph: @Composable (Color, Dp) -> Unit)

@Composable
private fun telltale(on: Boolean?, color: Color, description: Int, glyph: @Composable (Color, Dp) -> Unit): Telltale? =
    if (on == null) null else Telltale(color.takeIf { on }, stringResource(description).takeIf { on }, glyph = glyph)

@Composable
private fun blinker(blinker: Blinker?, toLeft: Boolean, hazard: Boolean): Telltale? {
    if (blinker == null) return null
    val words = stringResource(if (hazard) R.string.signal_hazard else if (toLeft) R.string.signal_left else R.string.signal_right)
    return Telltale(SignalGreen.takeIf { blinker.lit }, words.takeIf { blinker.on }, BLINKER) { color, size -> BlinkerGlyph(toLeft, color, size) }
}

/** One lamp for the engine brake and the retarder: the step the retarder is at or, without it, a letter for the engine brake. */
@Composable
private fun brake(signals: Signals): Telltale {
    val step = signals.retarder?.takeIf { it > 0 }
    val engine = signals.engineBrake == true
    val description = listOfNotNull(
        stringResource(R.string.signal_engine_brake).takeIf { engine },
        step?.let { stringResource(R.string.signal_retarder, it) },
    ).joinToString().ifEmpty { null }
    val mark = step?.toString() ?: stringResource(R.string.signal_engine_brake_mark).takeIf { engine }
    return Telltale(LampAmber.takeIf { signals.braking }, description) { color, size ->
        Box(contentAlignment = Alignment.Center) {
            BrakeRingGlyph(color, size)
            if (mark != null) Text(mark, style = dialText(size * 0.42f, FontWeight.Bold), color = color, maxLines = 1, softWrap = false)
        }
    }
}

/** The bar, as large as its room allows. While a warning is lit a press ([onOpen]) tells what is wrong. */
@Composable
fun LampBar(readings: Readings, fresh: Boolean, style: DashboardStyle, onOpen: () -> Unit) {
    // These panels are as black as a plate themselves.
    val onPlate = style != DashboardStyle.MODERN && style != DashboardStyle.VFD && style != DashboardStyle.COCKPIT
    val dark = when (style) {
        DashboardStyle.MODERN, DashboardStyle.COCKPIT -> DarkOnScreen
        DashboardStyle.RETRO -> DarkOnBlack
        DashboardStyle.SIGNS -> DarkOnSign
        DashboardStyle.VFD -> DarkOnGlass
    }
    val signals = readings.signals.takeIf { readings.shows(TelemetryWidget.SIGNALS) } ?: Signals()
    val left = blinker(signals.left, toLeft = true, signals.hazard)
    val right = blinker(signals.right, toLeft = false, signals.hazard)
    val warnings = readings.lampPlaces.takeIf { readings.shows(TelemetryWidget.WARNINGS) }.orEmpty().map { lamp ->
        val on = lamp in readings.lamps
        Telltale((if (lamp == Lamp.ADBLUE) LampAmber else DashboardRed).takeIf { on }, stringResource(lampName(lamp)).takeIf { on }) { color, size -> LampGlyph(lamp, color, size) }
    }
    val lamps = listOfNotNull(
        left,
        telltale(signals.parkingLights, SignalGreen, R.string.signal_parking_lights) { color, size -> ParkingLightsGlyph(color, size) },
        telltale(signals.lowBeam, SignalGreen, R.string.signal_low_beam) { color, size -> LowBeamGlyph(color, size) },
        telltale(signals.highBeam, BeamBlue, R.string.signal_high_beam) { color, size -> HighBeamGlyph(color, size) },
        telltale(signals.beacon, LampAmber, R.string.signal_beacon) { color, size -> BeaconGlyph(color, size) },
        if (readings.signals.tellsBrakes && readings.shows(TelemetryWidget.BRAKES)) brake(readings.signals) else null,
        telltale(signals.differentialLock, LampAmber, R.string.signal_differential_lock) { color, size -> DifferentialLockGlyph(color, size) },
        telltale(signals.liftAxle, LampAmber, R.string.signal_lift_axle) { color, size -> LiftAxleGlyph(color, size) },
    ) + warnings + listOfNotNull(right)
    if (lamps.isEmpty()) return
    val visibility = freshVisibility(fresh)
    val open = onOpen.takeIf { readings.showsLamps }
    val label = stringResource(R.string.detail_show)
    BoxWithConstraints {
        val shares = lamps.fold(GAP * (lamps.size - 1)) { sum, lamp -> sum + lamp.size } + if (onPlate) PLATE_SIDE * 2 else 0f
        // A little less than fits: each size is rounded to whole pixels, and the last lamp would pay for all of them.
        val lamp = minOf(LampLargest, maxWidth / shares - 0.5.dp, maxHeight / (if (onPlate) PLATE_HEIGHT else BLINKER))
        // In a narrow window, as a split screen, what stands beside them can leave no room for lamps that can be told apart.
        if (lamp < LampLeast) return@BoxWithConstraints
        val plate = when (style) {
            DashboardStyle.MODERN, DashboardStyle.VFD, DashboardStyle.COCKPIT -> Modifier
            DashboardStyle.RETRO -> Modifier.background(Chrome, CabShapes.inner).padding(MetalEdge).background(Plate, CabShapes.inner)
            DashboardStyle.SIGNS -> Modifier.background(SignBlack, CabShapes.inner).padding(MetalEdge)
        }
        Row(
            Modifier.clip(CabShapes.inner)
                .then(if (open == null) Modifier else Modifier.clickable(onClickLabel = label, role = Role.Button, onClick = open))
                .then(plate)
                .then(if (onPlate) Modifier.padding(horizontal = lamp * PLATE_SIDE - 2.dp, vertical = lamp * 0.14f) else Modifier)
                .graphicsLayer { alpha = visibility.value },
            horizontalArrangement = Arrangement.spacedBy(lamp * GAP),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (one in lamps) {
                Box(Modifier.size(lamp * one.size).clearAndSetSemantics { one.description?.let { contentDescription = it } }, contentAlignment = Alignment.Center) {
                    one.glyph(one.lit ?: dark, lamp * one.size)
                }
            }
        }
    }
}
