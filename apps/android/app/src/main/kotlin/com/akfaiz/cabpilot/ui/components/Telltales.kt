package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Blinker
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.Signals

/*
 * The lamps of the lights and brakes the driver works. They stand in the corners a round gauge leaves free, always in
 * the same place and dark while off, so nothing moves when one is lit. Their colors are those of a real dashboard.
 */

private val SignalGreen = Color(0xFF3BE07C)
private val BeamBlue = Color(0xFF5AA2FF)
private val BrakeAmber = Color(0xFFFFB02E)
private val DarkOnNavy = Color(0xFF1E3A50)
private val DarkOnBlack = Color(0xFF514C44)
private val LampFace = Color(0xFF1B1A18)

/** A lamp is this share of the gauge, and larger where there is [LampSpare] beside it: as large as clears the circle. */
private const val LAMP_SIZE = 0.16f
private const val LAMP_SPARE_SHARE = 0.6f
private val LampSpare = 12.dp
private val LampLargest = 48.dp

/** Smaller than this the coolant's temperature cannot be read; its warning has a card of its own. */
private val CoolantSmallest = 8.dp

/** One lamp at each upper corner of a gauge [size] wide, in a place [room] wide. */
@Composable
private fun CornerLamps(size: Dp, room: Dp, left: @Composable (Dp) -> Unit, right: @Composable (Dp) -> Unit) {
    val spare = ((room - size) / 2).coerceAtMost(LampSpare)
    val lamp = (size * LAMP_SIZE + spare * LAMP_SPARE_SHARE).coerceAtMost(LampLargest)
    Box(Modifier.size(size + spare * 2, size)) {
        Box(Modifier.align(Alignment.TopStart)) { left(lamp) }
        Box(Modifier.align(Alignment.TopEnd)) { right(lamp) }
    }
}

/** [description] is what a screen reader says, null while there is nothing to say. */
@Composable
private fun Telltale(size: Dp, lit: Color?, description: String?, fresh: Boolean, retro: Boolean, glyph: @Composable (Color, Dp) -> Unit) {
    val visibility = gaugeVisibility(fresh)
    val said = Modifier.clearAndSetSemantics { if (description != null) contentDescription = description }
    Box(Modifier.size(size).then(said).graphicsLayer { alpha = visibility.value }, contentAlignment = Alignment.Center) {
        if (retro) {
            Box(Modifier.fillMaxSize().background(Chrome, CircleShape).padding(size * 0.07f).background(LampFace, CircleShape))
            glyph(lit ?: DarkOnBlack, size * 0.68f)
        } else {
            glyph(lit ?: DarkOnNavy, size)
        }
    }
}

@Composable
private fun BlinkerLamp(blinker: Blinker?, toLeft: Boolean, description: String, size: Dp, fresh: Boolean, retro: Boolean) {
    if (blinker == null) return
    Telltale(size, SignalGreen.takeIf { blinker.lit }, description.takeIf { blinker.on }, fresh, retro) { color, glyph -> BlinkerGlyph(toLeft, color, glyph) }
}

/** By the speed: the left blinker and the high beam. With no [signals] there is nothing. */
@Composable
fun SpeedLamps(signals: Signals?, size: Dp, room: Dp, fresh: Boolean, retro: Boolean) {
    if (signals == null) return
    CornerLamps(
        size, room,
        left = { BlinkerLamp(signals.left, toLeft = true, stringResource(if (signals.hazard) R.string.signal_hazard else R.string.signal_left), it, fresh, retro) },
        right = { lamp ->
            signals.highBeam?.let { on ->
                Telltale(lamp, BeamBlue.takeIf { on }, stringResource(R.string.signal_high_beam).takeIf { on }, fresh, retro) { color, glyph -> HighBeamGlyph(color, glyph) }
            }
        },
    )
}

/** By the engine: its brake with the retarder, and the right blinker. */
@Composable
fun EngineLamps(readings: Readings, size: Dp, room: Dp, fresh: Boolean, retro: Boolean) {
    val signals = readings.signals
    CornerLamps(
        size, room,
        left = { if (signals.tellsBrakes && readings.shows(TelemetryWidget.BRAKES)) BrakeLamp(signals, it, fresh, retro) },
        right = {
            if (readings.shows(TelemetryWidget.SIGNALS)) {
                BlinkerLamp(signals.right, toLeft = false, stringResource(if (signals.hazard) R.string.signal_hazard else R.string.signal_right), it, fresh, retro)
            }
        },
    )
}

/** One lamp for both: the step the retarder is at or, without it, a letter for the engine brake. */
@Composable
private fun BrakeLamp(signals: Signals, size: Dp, fresh: Boolean, retro: Boolean) {
    val step = signals.retarder?.takeIf { it > 0 }
    val engine = signals.engineBrake == true
    val description = listOfNotNull(
        stringResource(R.string.signal_engine_brake).takeIf { engine },
        step?.let { stringResource(R.string.signal_retarder, it) },
    ).joinToString().ifEmpty { null }
    val mark = step?.toString() ?: stringResource(R.string.signal_engine_brake_mark).takeIf { engine }
    Telltale(size, BrakeAmber.takeIf { signals.braking }, description, fresh, retro) { color, glyph ->
        Box(contentAlignment = Alignment.Center) {
            BrakeRingGlyph(color, glyph)
            if (mark != null) Text(mark, style = dialText(glyph * 0.42f, FontWeight.Bold), color = color, maxLines = 1, softWrap = false)
        }
    }
}

/** The coolant's temperature in words [height] high, in [hot] while its warning is lit. */
@Composable
internal fun Coolant(readings: Readings, height: Dp, ink: Color, hot: Color) {
    val degrees = readings.coolant?.takeIf { readings.showsCoolant && height >= CoolantSmallest } ?: return
    val color = if (Lamp.WATER_TEMPERATURE in readings.lamps) hot else ink
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(height * 0.25f)) {
        LampGlyph(Lamp.WATER_TEMPERATURE, color, height * 1.25f)
        Text(stringResource(LocalUnits.current.coolant, degrees), style = dialText(height, FontWeight.SemiBold), color = color, maxLines = 1, softWrap = false)
    }
}
