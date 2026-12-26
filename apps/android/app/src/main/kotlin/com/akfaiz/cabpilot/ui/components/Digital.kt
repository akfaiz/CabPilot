package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.StatusColors

/*
 * The readings as figures, for the digital layout, which is the default: large enough to read at a glance, with no scale or needle. Like the
 * dials of the classic one (Gauges.kt) everything is a share of the reading's size.
 */

/** The engine's arc: half a turn, from the left over the top. */
private val EngineArc = DialScale(max = 3000, step = 1000, minorStep = 1000, start = 180f, sweep = 180f)

@Composable
internal fun DigitalSpeed(readings: Readings, size: Dp, visibility: State<Float>) {
    val shown = speedWords(readings)
    val ink = if (readings.overLimit) StatusColors.problem else Cab.colors.ink
    Dial(size, speedDescription(readings), visibility) {
        // Three digits need the width that two leave over.
        At(0.45f, size) { Text(shown, style = dialText(size * (if (shown.length > 2) 0.41f else 0.5f), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
        At(0.78f, size) { Text(stringResource(LocalUnits.current.speedWord), style = dialText(size * 0.145f), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
    }
}

/** The engine's speed with an arc that grows with it, red where it runs too fast, and the gear on a pill of its own above. */
@Composable
internal fun DigitalEngine(readings: Readings, size: Dp, visibility: State<Float>) {
    val rpm = readings.rpm
    val description = engineDescription(readings)
    val arc = if (rpm != null && rpm >= RpmTooFast.start) SignRed else Cab.colors.accent
    val reach = animateFloatAsState(Display.dialValue((rpm ?: 0).toFloat(), EngineArc.max), tween(220), label = "engineArc")
    Column(
        Modifier.clearAndSetSemantics { contentDescription = description },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(size * 0.09f),
    ) {
        if (readings.shows(TelemetryWidget.GEAR)) GearPill(readings, size, visibility)
        Dial(size, description, visibility) {
            Canvas(Modifier.fillMaxSize()) {
                if (reach.value > 0f) band(arc, EngineArc, 0f..reach.value, inset = 0.055f, width = 0.05f)
            }
            At(0.48f, size) { Text(rpmWords(readings), style = dialText(size * 0.255f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
            At(0.74f, size) { Text(stringResource(R.string.unit_rpm), style = dialText(size * 0.155f), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
        }
    }
}

/** The gear on a pill, sized for an engine's figure of [engine]: above it, or alone where the engine's is hidden. */
@Composable
internal fun GearPill(readings: Readings, engine: Dp, visibility: State<Float>) {
    val description = stringResource(R.string.map_gear_description, readings.gear)
    Panel(Modifier.clearAndSetSemantics { contentDescription = description }, shape = CabShapes.pill, elevation = OverlayElevation) {
        Text(
            readings.gear,
            Modifier.padding(horizontal = engine * 0.12f, vertical = engine * 0.035f).graphicsLayer { alpha = visibility.value },
            style = dialText(engine * 0.185f, FontWeight.Bold),
            maxLines = 1,
            softWrap = false,
        )
    }
}

/** What is in the tank, over a bar of how full it is; no bar from a PC that does not send how much the tank holds. */
@Composable
internal fun DigitalFuel(readings: Readings, size: Dp, visibility: State<Float>, onClick: () -> Unit) {
    val percent = readings.fuelPercent
    val description = fuelDescription(readings)
    val ink = if (readings.fuelAlert) StatusColors.problem else Cab.colors.ink
    val fill = if (readings.fuelAlert) StatusColors.problem else Cab.colors.accent
    val track = Cab.colors.line
    Panel(Modifier.size(size, size * 1.05f).describedButton(description, onClick), elevation = OverlayElevation) {
        Column(
            Modifier.fillMaxSize().pressable(onClick).padding(size * 0.1f).graphicsLayer { alpha = visibility.value },
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.SpaceEvenly,
        ) {
            EnergyGlyph(readings.electric, ink, size * 0.31f)
            // Litres and kWh are a longer word than a share.
            Text(fuelWords(readings), style = dialText(size * (if (percent == null) 0.2f else 0.25f), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
            if (percent != null) {
                Canvas(Modifier.fillMaxWidth().height(size * 0.1f)) {
                    val round = CornerRadius(this.size.height / 2)
                    drawRoundRect(track, cornerRadius = round)
                    val full = this.size.width * percent.coerceIn(0, 100) / 100
                    if (full > 0f) drawRoundRect(fill, size = Size(maxOf(full, this.size.height), this.size.height), cornerRadius = round)
                }
            }
        }
    }
}
