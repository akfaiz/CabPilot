package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.TripWarning
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme

/** Every scale of the engine's speed ends here. */
internal const val RPM_MAX = 3000

/**
 * The bands on the engine's dial: where a truck's diesel runs best, and where it runs too fast. The same for every
 * truck, as the PC does not send the engine's own limit.
 */
internal val RpmBest = 1000f..1500f

internal val RpmTooFast = 2500f..3000f

internal val BestGreen = Color(0xFF2EA66B)

internal val SignRed = Color(0xFFD5202A)

/** The red of the rings and bars: the sign's by day, and a lighter one that stands out from the navy by night. */
internal val RingRed: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFFFF6A60) else SignRed

/**
 * How wide each reading is at its usual size, and the limit's [sign] where it is not on the speed's.
 * Below the share [withRpm] of that size three readings are hard to read: the engine's gives its room to the others.
 */
private class ClusterSizes(val speed: Dp, val engine: Dp, val fuel: Dp, val sign: Dp, val withRpm: Float)

private val DialSizes = ClusterSizes(speed = 152.dp, engine = 126.dp, fuel = 90.dp, sign = 48.dp, withRpm = 0.76f)

/** The figures are larger than those of the dials, and read when smaller. */
private val DigitalSizes = ClusterSizes(speed = 144.dp, engine = 106.dp, fuel = 106.dp, sign = 45.dp, withRpm = 0.7f)

private val DialGap = 10.dp

/** The gear on its own is this share of the engine's width. */
private const val GEAR_WIDTH = 0.6f

/**
 * The readings in the corner of the map, in the way of the [layout]: the speed with the road's limit as its sign, the engine with
 * the gear, and the fuel. What the driver hid leaves its room to the others. They fit themselves to the room: larger with a large
 * text size, smaller beside a panel. [share] is how much of their usual size they are to be. [dials] goes on the readings
 * themselves. Old values are dimmed, so a truck that stopped never looks current.
 */
@Composable
fun GaugeCluster(readings: Readings, layout: MapLayout, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier = Modifier, dials: Modifier = Modifier, share: Float = 1f) = when (layout) {
    MapLayout.DIGITAL -> GaugesInRow(readings, classic = false, fresh, onFuel, modifier, dials, share)
    MapLayout.PANEL -> PanelReadings(readings, fresh, onFuel, modifier, dials, share)
    MapLayout.LCD -> LcdReadings(readings, fresh, onFuel, modifier, dials, share)
    MapLayout.MINIMALIST -> MinimalistReadings(readings, fresh, onFuel, modifier, dials)
    MapLayout.CLASSIC -> GaugesInRow(readings, classic = true, fresh, onFuel, modifier, dials, share)
}

/** Each reading by itself, side by side: as figures in rings, or as [classic] instruments. Where three would be too small the engine's is left out. */
@Composable
private fun GaugesInRow(readings: Readings, classic: Boolean, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier, dials: Modifier, share: Float) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) {
        val sizes = if (classic) DialSizes else DigitalSizes
        val speed = readings.shows(TelemetryWidget.SPEED)
        val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
        val engine = readings.shows(TelemetryWidget.ENGINE)
        val gear = readings.shows(TelemetryWidget.GEAR)
        val fuel = readings.shows(TelemetryWidget.FUEL)
        val cruise = readings.cruise.takeIf { readings.showsCruise }
        val others = listOfNotNull(if (speed) sizes.speed else if (limit != null) sizes.sign else null, sizes.fuel.takeIf { fuel })
        val all = others + listOfNotNull(if (engine) sizes.engine else if (gear) sizes.engine * GEAR_WIDTH else null)
        fun run(parts: List<Dp>) = parts.fold(0.dp) { sum, part -> sum + part } + DialGap * maxOf(0, parts.size - 1)
        val withEngine = others.isEmpty() || maxWidth / run(all) >= sizes.withRpm
        val tallest = maxOf(if (speed) sizes.speed else sizes.sign, if (engine) sizes.engine else 0.dp, if (fuel) sizes.fuel else 0.dp)
        val scale = fittedScale(maxOf(1.dp, run(if (withEngine) all else others)), tallest, share)
        val visibility = freshVisibility(fresh)
        Row(dials, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(DialGap * scale)) {
            if (speed && classic) {
                ClassicSpeed(readings, limit, cruise, sizes.speed * scale, visibility)
            } else if (speed) {
                DigitalSpeed(readings, limit, cruise, sizes.speed * scale, visibility)
            } else if (limit != null) {
                LimitSign(limit, sizes.sign * scale, Modifier, visibility)
            }
            if (withEngine && engine) {
                if (classic) ClassicEngine(readings, sizes.engine * scale, visibility) else DigitalEngine(readings, sizes.engine * scale, visibility)
            } else if (withEngine && gear) {
                if (classic) ClassicGear(readings, sizes.engine * scale, visibility) else DigitalGear(readings, sizes.engine * scale, visibility)
            }
            if (fuel) {
                if (classic) ClassicFuel(readings, sizes.fuel * scale, visibility, onFuel) else DigitalFuel(readings, sizes.fuel * scale, visibility, onFuel)
            }
        }
    }
}

/** The figure of each reading, and what a screen reader says of it: the same in every layout. */
internal fun speedWords(readings: Readings): String = readings.speed?.toString() ?: "–"

internal fun rpmWords(readings: Readings): String = readings.rpm?.let { "%,d".format(it) } ?: "–"

@Composable
internal fun fuelWords(readings: Readings): String =
    readings.fuelPercent?.let { stringResource(R.string.fuel_percent, it) } ?: readings.fuel?.let { stringResource(if (readings.electric) R.string.battery_kwh else LocalUnits.current.volume, it) } ?: "–"

@Composable
internal fun speedDescription(readings: Readings): String =
    stringResource(if (readings.overLimit) LocalUnits.current.speedOverDescription else LocalUnits.current.speedDescription, speedWords(readings))

@Composable
internal fun engineDescription(readings: Readings): String =
    if (readings.shows(TelemetryWidget.GEAR)) stringResource(R.string.map_engine_description, readings.gear, rpmWords(readings))
    else stringResource(R.string.map_rpm_description, rpmWords(readings))

@Composable
internal fun fuelDescription(readings: Readings): String {
    val range = readings.fuelRange?.let { stringResource(LocalUnits.current.longDistance, "%,d".format(it)) }
    val words = if (range == null) stringResource(if (readings.electric) R.string.map_battery_description else R.string.map_fuel_description, fuelWords(readings))
    else stringResource(if (readings.electric) R.string.map_battery_range_description else R.string.map_fuel_range_description, fuelWords(readings), range)
    return if (TripWarning.FUEL in readings.warnings) "$words, ${tripWarningWords(TripWarning.FUEL, readings.electric)}" else words
}

/** A road sign: a red ring around the number, black on white in either theme, as on the road. */
@Composable
internal fun LimitSign(limit: Int, size: Dp, modifier: Modifier, visibility: State<Float>, elevation: Dp = OverlayElevation) {
    val description = stringResource(R.string.speed_limit_description, limit.toString())
    Box(
        modifier.size(size).face(CircleShape, Color.White, elevation = elevation).border(size * 0.095f, SignRed, CircleShape)
            .clearAndSetSemantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) {
        Text(limit.toString(), style = dialText(size * 0.4f, FontWeight.Bold), color = Color(0xFF141414), maxLines = 1, softWrap = false, modifier = Modifier.graphicsLayer { alpha = visibility.value })
    }
}
