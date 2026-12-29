package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.theme.StatusColors

/*
 * The readings as figures inside rings, for the digital layout, which is the default: each figure is large enough to read
 * at a glance, and its ring says how much that is, with no scale or needle. Like the dials of the classic one (ClassicGauges.kt)
 * everything is a share of the reading's size.
 */

/** Every ring is open at the bottom by a quarter. */
private const val RING_START = 135f
private const val RING_SWEEP = 270f

private val EngineRing = DialScale(max = RPM_MAX, step = 1000, minorStep = 1000, start = RING_START, sweep = RING_SWEEP)

private val FuelRing = DialScale(max = 100, step = 50, minorStep = 50, start = RING_START, sweep = RING_SWEEP)

/** What one segment of the speed's ring stands for, in the driver's unit. */
private const val SPEED_SEGMENT = 5

/** The room between two segments, in degrees. */
private const val SEGMENT_GAP = 1.8f

/** Where the speed's ring lies, and how wide it is: shares of the reading's size. */
private const val SPEED_INSET = 0.045f
private const val SPEED_WIDTH = 0.076f

/** The same for the smaller two. */
private const val RING_INSET = 0.076f
private const val RING_WIDTH = 0.066f

/**
 * The speed in a ring of segments that fill with it. The road's [limit] is a red mark on the ring, with what lies past it in
 * red, and its sign stands in the ring's opening; the speed the [cruise] control holds is over the figure, and a pointer in the ring.
 */
@Composable
internal fun DigitalSpeed(readings: Readings, limit: Int?, cruise: Int?, size: Dp, visibility: State<Float>) {
    val shown = speedWords(readings)
    val ink = if (readings.overLimit) StatusColors.problem else Cab.colors.ink
    val max = LocalUnits.current.speedDialMax
    val ring = DialScale(max, step = 20, minorStep = SPEED_SEGMENT, start = RING_START, sweep = RING_SWEEP)
    val reach = animateFloatAsState(Display.dialValue((readings.speed ?: 0).toFloat(), max), tween(220), label = "speedRing")
    val track = Cab.colors.line
    val fill = Cab.colors.accent
    val face = Cab.colors.card
    val red = RingRed
    val redTrack = red.copy(alpha = if (LocalDarkTheme.current) 0.32f else 0.18f)
    Box {
        Dial(size, speedDescription(readings), visibility) {
            Canvas(Modifier.fillMaxSize()) {
                val end = max.toFloat()
                val allowed = limit?.toFloat()?.coerceAtMost(end) ?: end
                segments(track, ring, 0f..allowed)
                if (allowed < end) segments(redTrack, ring, allowed..end)
                segments(fill, ring, 0f..minOf(reach.value, allowed))
                if (reach.value > allowed) segments(red, ring, allowed..reach.value)
                if (limit != null && limit <= max) {
                    // The face shows on both sides of the mark, so it stands apart from the segments.
                    limitMark(face, ring.degrees(allowed), 0.049f)
                    limitMark(red, ring.degrees(allowed), 0.024f)
                }
                if (cruise != null) cruiseMark(fill, ring.degrees(Display.dialValue(cruise.toFloat(), max)))
            }
            // Three digits need the width that two leave over.
            At(0.45f, size) { Text(shown, style = dialText(size * (if (shown.length > 2) 0.29f else 0.37f), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
            At(0.66f, size) { Text(stringResource(LocalUnits.current.speedWord), style = dialText(size * 0.085f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
        }
        if (cruise != null) At(0.225f, size) { CruiseFigure(cruise, size * 0.094f, visibility) }
        if (limit != null) At(0.85f, size) { LimitSign(limit, size * 0.25f, Modifier, visibility, elevation = 0.dp) }
    }
}

/** The speed the cruise control holds, by its picture. */
@Composable
private fun CruiseFigure(cruise: Int, text: Dp, visibility: State<Float>) {
    val description = stringResource(LocalUnits.current.cruiseDescription, cruise.toString())
    Row(
        Modifier.clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(text * 0.2f),
    ) {
        CruiseGlyph(Cab.colors.accent, text * 1.15f)
        Text(cruise.toString(), style = dialText(text, FontWeight.Bold), color = Cab.colors.accent, maxLines = 1, softWrap = false)
    }
}

/** The part of the speed's ring over [range], cut into segments; the ends of the range cut one where they fall in it. */
private fun DrawScope.segments(color: Color, ring: DialScale, range: ClosedFloatingPointRange<Float>) {
    val half = SEGMENT_GAP / 2 * ring.max / ring.sweep
    for (value in 0 until ring.max step ring.minorStep) {
        val from = maxOf(value + half, range.start)
        val to = minOf(value + ring.minorStep - half, range.endInclusive)
        if (to > from) band(color, ring, from..to, SPEED_INSET, SPEED_WIDTH)
    }
}

/** A line across the speed's ring, a little longer than that is wide. */
private fun DrawScope.limitMark(color: Color, degrees: Float, width: Float) = rotate(degrees) {
    drawLine(color, center.copy(x = size.width * 0.865f), center.copy(x = size.width * 0.968f), strokeWidth = size.width * width)
}

/** A small pointer on the inside of the speed's ring. */
private fun DrawScope.cruiseMark(color: Color, degrees: Float) = rotate(degrees) {
    val pointer = Path().apply {
        moveTo(size.width * 0.862f, center.y)
        lineTo(size.width * 0.818f, center.y - size.width * 0.026f)
        lineTo(size.width * 0.818f, center.y + size.width * 0.026f)
        close()
    }
    drawPath(pointer, color)
}

/**
 * The gear with the engine's speed under it, in a ring that fills with that and is red where it runs too fast. A thin line
 * around it marks where the engine runs best, and where too fast. With the gear hidden the engine's speed stands alone.
 */
@Composable
internal fun DigitalEngine(readings: Readings, size: Dp, visibility: State<Float>) {
    val rpm = readings.rpm
    val red = RingRed
    val fill = if (rpm != null && rpm >= RpmTooFast.start) red else Cab.colors.accent
    val track = Cab.colors.line
    val reach = animateFloatAsState(Display.dialValue((rpm ?: 0).toFloat(), EngineRing.max), tween(220), label = "engineRing")
    val gear = readings.shows(TelemetryWidget.GEAR)
    Dial(size, engineDescription(readings), visibility) {
        Canvas(Modifier.fillMaxSize()) {
            band(BestGreen, EngineRing, RpmBest, inset = 0.028f, width = 0.028f)
            band(red, EngineRing, RpmTooFast, inset = 0.028f, width = 0.028f)
            ring(track, fill, EngineRing, reach.value)
        }
        if (gear) At(0.42f, size) { Text(readings.gear, style = dialText(size * 0.28f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
        At(if (gear) 0.67f else 0.48f, size) { Text(rpmWords(readings), style = dialText(size * (if (gear) 0.145f else 0.23f), FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
        At(if (gear) 0.825f else 0.7f, size) { Text(stringResource(R.string.unit_rpm), style = dialText(size * 0.105f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
    }
}

/** A ring of the smaller readings, filled up to [value]. */
private fun DrawScope.ring(track: Color, fill: Color, scale: DialScale, value: Float) {
    band(track, scale, 0f..scale.max.toFloat(), RING_INSET, RING_WIDTH)
    if (value > 0f) band(fill, scale, 0f..value, RING_INSET, RING_WIDTH)
}

/** The gear on a pill of its own, where the engine's speed is hidden; sized for that being [engine] wide. */
@Composable
internal fun DigitalGear(readings: Readings, engine: Dp, visibility: State<Float>) {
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

/** As large as four digits and the unit can be in the opening of the ring on a narrow screen. */
private val SmallestRange = 9.5.dp

/**
 * What is in the tank, in a ring of how full that is, and how far it goes in the ring's opening. No ring from a PC that does not
 * send how much the tank holds.
 */
@Composable
internal fun DigitalFuel(readings: Readings, size: Dp, visibility: State<Float>, onClick: () -> Unit) {
    val percent = readings.fuelPercent
    val ink = if (readings.fuelAlert) StatusColors.problem else Cab.colors.ink
    val fill = if (readings.fuelAlert) StatusColors.problem else Cab.colors.accent
    val track = Cab.colors.line
    Dial(size, fuelDescription(readings), visibility, onClick = onClick) {
        if (percent != null) Canvas(Modifier.fillMaxSize()) { ring(track, fill, FuelRing, percent.coerceIn(0, FuelRing.max).toFloat()) }
        At(0.33f, size) { EnergyGlyph(readings.electric, ink, size * 0.2f) }
        // Litres and kWh are a longer word than a share.
        At(0.585f, size) { Text(fuelWords(readings), style = dialText(size * (if (percent == null) 0.18f else 0.225f), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
        readings.fuelRange?.let { range ->
            // In the small ring of a narrow screen it keeps a size that can be read, lower down, clear of the ends of the ring.
            val words = (size * 0.113f).coerceAtLeast(SmallestRange)
            At(if (words > size * 0.113f) 0.855f else 0.83f, size) { Text(stringResource(LocalUnits.current.longDistance, "%,d".format(range)), style = dialText(words, FontWeight.SemiBold), color = ink, maxLines = 1, softWrap = false) }
        }
    }
}

/** A round face that floats over the map; what is on it is dimmed by [visibility], the face never. */
@Composable
private fun Dial(size: Dp, description: String, visibility: State<Float>, onClick: (() -> Unit)? = null, content: @Composable BoxScope.() -> Unit) {
    Panel(Modifier.size(size).describedButton(description, onClick), shape = CircleShape, elevation = OverlayElevation) {
        Box(Modifier.fillMaxSize().pressable(onClick).graphicsLayer { alpha = visibility.value }, content = content)
    }
}
