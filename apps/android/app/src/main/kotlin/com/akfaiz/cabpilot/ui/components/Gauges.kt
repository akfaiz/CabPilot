package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.Signals
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/** What the dials and the pills show, already in the driver's units ([LocalUnits]); null is what the game does not say. */
data class Readings(
    val speed: Int?,
    val limit: Int?,
    val rpm: Int?,
    val gear: String,
    /** The share of the tank that is full. */
    val fuelPercent: Int?,
    /** What is in the tank, for a PC that does not send how much it holds. */
    val fuel: Int?,
    /** What the tank holds; null from a PC that does not send it. */
    val fuelCapacity: Int?,
    /** How far the fuel goes, as the game estimates it. */
    val fuelRange: Int?,
    /** The game's low fuel warning is lit. */
    val lowFuel: Boolean,
    /** The truck is electric: the fuel is its battery, and its liters are kWh. */
    val electric: Boolean,
    /** In-game minutes until the driver has to sleep. */
    val sleepMinutes: Int?,
    /** In-game minutes until the next mandatory break. */
    val breakMinutes: Int?,
    /** The speed the cruise control holds; null while it is off. */
    val cruise: Int? = null,
    /** The truck's odometer, as the game counts it. */
    val odometer: Int? = null,
    /** The dashboard's lamps that are lit. */
    val lamps: List<Lamp> = emptyList(),
    /** Null while nothing is damaged. */
    val damage: DamageFigures? = null,
    val job: JobFigures? = null,
    /** The lights and brakes the driver works. */
    val signals: Signals = Signals(),
    /** What the dashboard's small gauges show. */
    val instruments: List<Instrument> = emptyList(),
    /** The warning lamps that have a place on the dashboard, lit or not. */
    val lampPlaces: List<Lamp> = emptyList(),
    /** What the driver does not want on the map. */
    val shown: Set<TelemetryWidget> = TelemetryWidget.entries.toSet(),
) {
    fun shows(widget: TelemetryWidget): Boolean = widget in shown

    /** Whether each card beside the readings is there: the game tells it, and the driver did not hide it. */
    val showsLowFuel: Boolean get() = lowFuel && shows(TelemetryWidget.FUEL)
    val showsBreak: Boolean get() = breakMinutes != null && shows(TelemetryWidget.BREAK)
    val showsSleep: Boolean get() = sleepMinutes != null && shows(TelemetryWidget.SLEEP)

    /** The set speed stands by the speed, and goes where that goes. */
    val showsCruise: Boolean get() = cruise != null && shows(TelemetryWidget.CRUISE) && shows(TelemetryWidget.SPEED)
    val showsLamps: Boolean get() = lamps.isNotEmpty() && shows(TelemetryWidget.WARNINGS)
    val showsDamage: Boolean get() = damage != null && shows(TelemetryWidget.DAMAGE)
    val shownInstruments: List<Instrument> get() = instruments.filter { shows(it.kind.widget) }
    val showsJob: Boolean get() = job != null && shows(TelemetryWidget.JOB)

    /** Both times are there and read the same, so one card says both. Anything at or under zero reads alike. */
    val restsMerged: Boolean get() = showsBreak && showsSleep && breakMinutes?.coerceAtLeast(0) == sleepMinutes?.coerceAtLeast(0)

    /** How many cards the times left take. */
    val restCards: Int get() = if (restsMerged) 1 else listOf(showsBreak, showsSleep).count { it }

    /** The truck is faster than the road allows. */
    val overLimit: Boolean get() = Display.isOverLimit(speed, limit)
}

/** A dial's scale: from 0 at [start] degrees (clockwise from three o'clock) over [sweep] degrees to [max]. */
internal class DialScale(val max: Int, val step: Int, val minorStep: Int, val start: Float, val sweep: Float) {
    fun degrees(value: Float) = start + sweep * value / max
}

private fun speedScale(max: Int) = DialScale(max, step = 20, minorStep = 5, start = 152f, sweep = 236f)
private val RpmScale = DialScale(max = 3000, step = 1000, minorStep = 250, start = 165f, sweep = 210f)
private val FuelScale = DialScale(max = 100, step = 50, minorStep = 25, start = 150f, sweep = 240f)

/**
 * The bands on the engine's dial: where a truck's diesel runs best, and where it runs too fast. The same for every
 * truck, as the PC does not send the engine's own limit.
 */
internal val RpmBest = 1000f..1500f
internal val RpmTooFast = 2500f..3000f
internal val BestGreen = Color(0xFF2EA66B)
internal val SignRed = Color(0xFFD5202A)

/**
 * How wide each reading is at its usual size, the limit's [sign], and how far that stands out above the speed ([rise]).
 * They grow with the text size setting no further than [largest]: the figures are large to begin with.
 */
private class ClusterSizes(val speed: Dp, val engine: Dp, val fuel: Dp, val sign: Dp, val rise: Dp, val largest: Float)

private val DialSizes = ClusterSizes(speed = 144.dp, engine = 126.dp, fuel = 86.dp, sign = 48.dp, rise = 38.dp, largest = 1.3f)
private val DigitalSizes = ClusterSizes(speed = 121.dp, engine = 93.dp, fuel = 77.dp, sign = 45.dp, rise = 42.dp, largest = 1.1f)
private val DialGap = 10.dp

/** The gear on its own is this share of the engine's width, and the engine with the gear above it this much of its height. */
private const val GEAR_WIDTH = 0.6f
private const val ENGINE_HEIGHT = 1.4f

/** Below this share of their size three readings are hard to read: the engine's gives its room to the others. */
private const val SMALLEST_WITH_RPM = 0.78f

/** However short of room, no smaller than this. */
private const val SMALLEST = 0.6f

/** The readings take no more than this share of the height. */
private const val HEIGHT_SHARE = 0.5f

/**
 * The readings in the corner of the map: the speed with the road's limit as its sign, the engine with the gear, and the
 * fuel, as figures or, in the classic [layout], as dials with needles (the minimalist one has [ReadingChips]). What the
 * driver hid leaves its room to the others. They fit themselves to the room: larger with a large text size, smaller
 * beside a panel, and without the engine's where they would be too small with it. [dials] goes on the readings themselves. Old values are dimmed, so a needle
 * that stopped never looks current.
 */
@Composable
fun GaugeCluster(readings: Readings, layout: MapLayout, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier = Modifier, dials: Modifier = Modifier) {
    if (layout == MapLayout.MINIMALIST) {
        BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) {
            ReadingChips(readings, fresh, tight = maxWidth < ChipsWidth * LocalDensity.current.fontScale, dials, onFuel)
        }
        return
    }
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) {
        val classic = layout == MapLayout.CLASSIC
        val sizes = if (classic) DialSizes else DigitalSizes
        val speed = readings.shows(TelemetryWidget.SPEED)
        val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
        val engine = readings.shows(TelemetryWidget.ENGINE)
        val gear = readings.shows(TelemetryWidget.GEAR)
        val fuel = readings.shows(TelemetryWidget.FUEL)
        val cruise = readings.cruise.takeIf { readings.showsCruise }
        // The signs stand over the speed's shoulders; their room is kept while there is no limit or set speed to show.
        val rise = if (speed && (readings.shows(TelemetryWidget.SPEED_LIMIT) || readings.shows(TelemetryWidget.CRUISE))) sizes.rise else 0.dp
        val others = listOfNotNull(if (speed) sizes.speed else if (limit != null) sizes.sign else null, sizes.fuel.takeIf { fuel })
        val all = others + listOfNotNull(if (engine) sizes.engine else if (gear) sizes.engine * GEAR_WIDTH else null)
        fun run(parts: List<Dp>) = parts.fold(0.dp) { sum, part -> sum + part } + DialGap * maxOf(0, parts.size - 1)
        val withEngine = others.isEmpty() || maxWidth / run(all) >= SMALLEST_WITH_RPM
        val tallest = maxOf(if (speed) sizes.speed + rise else sizes.sign, if (engine) sizes.engine * ENGINE_HEIGHT else 0.dp, if (fuel) sizes.fuel * 1.05f else 0.dp)
        val scale = minOf(
            LocalDensity.current.fontScale.coerceIn(1f, sizes.largest),
            maxWidth / maxOf(1.dp, run(if (withEngine) all else others)),
            maxHeight * HEIGHT_SHARE / tallest,
        ).coerceAtLeast(SMALLEST)
        val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "gaugesFresh")
        Row(dials, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(DialGap * scale)) {
            if (speed || limit != null) {
                Box(Modifier.padding(top = rise * scale)) {
                    if (speed) {
                        if (classic) SpeedDial(readings, sizes.speed * scale, visibility) else DigitalSpeed(readings, sizes.speed * scale, visibility)
                    }
                    limit?.let { LimitSign(it, sizes.sign * scale, Modifier.offset(y = -rise * scale), visibility) }
                    cruise?.let { CruiseSign(it, sizes.sign * scale, Modifier.align(Alignment.TopEnd).offset(y = -rise * scale), visibility) }
                }
            }
            if (withEngine && engine) {
                if (classic) RpmDial(readings, sizes.engine * scale, visibility) else DigitalEngine(readings, sizes.engine * scale, visibility)
            } else if (withEngine && gear) {
                GearPill(readings, DigitalSizes.engine * scale, visibility)
            }
            if (fuel) {
                if (classic) FuelDial(readings, sizes.fuel * scale, visibility, onFuel) else DigitalFuel(readings, sizes.fuel * scale, visibility, onFuel)
            }
        }
    }
}

/** The speed the cruise control holds, on a pill beside the limit's [sign]. */
@Composable
private fun CruiseSign(kmh: Int, sign: Dp, modifier: Modifier, visibility: State<Float>) {
    val description = stringResource(LocalUnits.current.cruiseDescription, kmh.toString())
    Panel(modifier.clearAndSetSemantics { contentDescription = description }, shape = CabShapes.pill, elevation = OverlayElevation) {
        Row(
            Modifier.padding(horizontal = sign * 0.2f, vertical = sign * 0.12f).graphicsLayer { alpha = visibility.value },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sign * 0.1f),
        ) {
            CruiseGlyph(Cab.colors.accent, sign * 0.4f)
            Text(kmh.toString(), style = dialText(sign * 0.38f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
        }
    }
}

/** A round face that floats over the map; what is on it is dimmed by [visibility], the face never. */
@Composable
internal fun Dial(size: Dp, description: String, visibility: State<Float>, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null, content: @Composable BoxScope.() -> Unit) {
    Panel(modifier.size(size).describedButton(description, onClick), shape = CircleShape, elevation = OverlayElevation) {
        Box(Modifier.fillMaxSize().pressable(onClick).graphicsLayer { alpha = visibility.value }, content = content)
    }
}

/** Words that are part of a dial's picture: sized with the dial, not with the text size setting. */
@Composable
internal fun dialText(size: Dp, weight: FontWeight = FontWeight.Medium): TextStyle {
    val sp = with(LocalDensity.current) { size.toSp() }
    return TabularNumbers.copy(
        fontSize = sp,
        lineHeight = sp * 1.1f,
        fontWeight = weight,
        lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
    )
}

/** The figure of each reading, and what a screen reader says of it: the same in either layout. */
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
    return if (range == null) stringResource(if (readings.electric) R.string.map_battery_description else R.string.map_fuel_description, fuelWords(readings))
    else stringResource(if (readings.electric) R.string.map_battery_range_description else R.string.map_fuel_range_description, fuelWords(readings), range)
}

/** Puts words on a dial with their middle at [x] and [y], shares of the dial's size. */
@Composable
internal fun BoxScope.At(y: Float, dial: Dp, x: Float = 0.5f, content: @Composable () -> Unit) {
    Box(Modifier.align(Alignment.Center).offset(dial * (x - 0.5f), dial * (y - 0.5f))) { content() }
}

@Composable
private fun SpeedDial(readings: Readings, size: Dp, visibility: State<Float>) {
    val speed = readings.speed
    val scale = speedScale(LocalUnits.current.speedDialMax)
    Dial(size, speedDescription(readings), visibility) {
        Scale(scale, size * 0.092f) { it.toString() }
        if (speed != null) Needle(scale, speed.toFloat())
        val ink = if (readings.overLimit) StatusColors.problem else Cab.colors.ink
        At(0.735f, size) { Text(speedWords(readings), style = dialText(size * 0.205f, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
        At(0.88f, size) { Text(stringResource(LocalUnits.current.speedWord), style = dialText(size * 0.088f), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
    }
}

@Composable
private fun RpmDial(readings: Readings, size: Dp, visibility: State<Float>) {
    val rpm = readings.rpm
    val unit = stringResource(R.string.unit_rpm)
    Dial(size, engineDescription(readings), visibility) {
        Scale(RpmScale, size * 0.1f, listOf(RpmBest to BestGreen, RpmTooFast to SignRed)) { (it / 1000).toString() }
        // To the side, where no needle stands at the speeds an engine is driven at.
        At(0.44f, size, x = 0.72f) { Text(stringResource(R.string.rpm_scale), style = dialText(size * 0.072f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
        if (rpm != null) Needle(RpmScale, rpm.toFloat())
        if (readings.shows(TelemetryWidget.GEAR)) {
            At(0.635f, size) {
                Box(Modifier.background(Cab.colors.ink, CabShapes.pill).padding(horizontal = size * 0.06f, vertical = size * 0.012f)) {
                    Text(readings.gear, style = dialText(size * 0.098f, FontWeight.Bold), color = Cab.colors.card, maxLines = 1, softWrap = false)
                }
            }
        }
        At(0.775f, size) { Text(rpmWords(readings), style = dialText(size * 0.13f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
        At(0.89f, size) { Text(unit, style = dialText(size * 0.085f), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
    }
}

@Composable
private fun FuelDial(readings: Readings, size: Dp, visibility: State<Float>, onClick: () -> Unit) {
    val percent = readings.fuelPercent
    val empty = stringResource(R.string.fuel_dial_empty)
    val half = stringResource(R.string.fuel_dial_half)
    val full = stringResource(R.string.fuel_dial_full)
    val ink = if (readings.lowFuel) StatusColors.problem else Cab.colors.ink
    Dial(size, fuelDescription(readings), visibility, onClick = onClick) {
        Scale(FuelScale, size * 0.12f) {
            when (it) {
                0 -> empty
                FuelScale.max -> full
                else -> half
            }
        }
        // Under the hub, where the needle never goes.
        At(0.665f, size) { EnergyGlyph(readings.electric, ink, size * 0.17f) }
        if (percent != null) Needle(FuelScale, percent.toFloat(), if (readings.lowFuel) StatusColors.problem else Cab.colors.accent)
        At(0.835f, size) { Text(fuelWords(readings), style = dialText(size * 0.165f, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
    }
}

/** A stretch of the ring, [inset] and [width] being shares of the dial's width. */
internal fun DrawScope.band(color: Color, scale: DialScale, range: ClosedFloatingPointRange<Float>, inset: Float, width: Float) {
    val line = size.width * width
    val edge = size.width * inset + line / 2
    val from = scale.degrees(range.start)
    drawArc(
        color,
        from,
        scale.degrees(range.endInclusive) - from,
        useCenter = false,
        topLeft = Offset(edge, edge),
        size = Size(size.width - edge * 2, size.height - edge * 2),
        style = Stroke(line),
    )
}

/** The ticks and numbers of a dial, and its colored bands. Laid out once per size, not with each new reading. */
@Composable
private fun Scale(scale: DialScale, numbers: Dp, bands: List<Pair<ClosedFloatingPointRange<Float>, Color>> = emptyList(), words: (Int) -> String) {
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(numbers, FontWeight.SemiBold)
    val ink = Cab.colors.ink
    // A layer of its own, so the needle over it moves without drawing the scale again.
    Box(
        Modifier.fillMaxSize().graphicsLayer().drawWithCache {
            val center = Offset(size.width / 2, size.height / 2)
            fun at(degrees: Float, share: Float): Offset {
                val angle = Math.toRadians(degrees.toDouble())
                return center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (size.width * share)
            }
            val labels = (0..scale.max step scale.step).map { value ->
                val text = measurer.measure(words(value), style, maxLines = 1)
                // A wide number stands further in than a narrow one, so all of them keep the same distance to their ticks.
                val angle = Math.toRadians(scale.degrees(value.toFloat()).toDouble())
                val half = Offset(text.size.width / 2f, text.size.height / 2f)
                val reach = (abs(cos(angle)) * half.x + abs(sin(angle)) * half.y * 0.7).toFloat()
                text to at(scale.degrees(value.toFloat()), 0.395f - reach / size.width) - half
            }
            onDrawBehind {
                for ((range, color) in bands) band(color, scale, range, inset = 0.035f, width = 0.026f)
                for (value in 0..scale.max step scale.minorStep) {
                    val degrees = scale.degrees(value.toFloat())
                    val major = value % scale.step == 0
                    drawLine(ink, at(degrees, 0.465f), at(degrees, if (major) 0.415f else 0.44f), strokeWidth = size.width * (if (major) 0.015f else 0.008f))
                }
                for ((text, topLeft) in labels) drawText(text, color = ink, topLeft = topLeft)
            }
        },
    )
}

/** The needle: it glides to each new reading, and rests on the last mark when the reading is past it. */
@Composable
private fun Needle(scale: DialScale, value: Float, color: Color = Cab.colors.accent) {
    val shown = animateFloatAsState(Display.dialValue(value, scale.max), tween(220), label = "needle")
    val hub = Cab.colors.ink
    Spacer(
        Modifier.fillMaxSize().drawWithCache {
            val w = size.width
            // Only turned from frame to frame: the shape is made once for each size.
            val needle = Path().apply {
                moveTo(w * 0.5f, w * 0.483f)
                lineTo(w * 0.885f, w * 0.493f)
                lineTo(w * 0.885f, w * 0.507f)
                lineTo(w * 0.5f, w * 0.517f)
                close()
            }
            val edge = Stroke(w * 0.006f, cap = StrokeCap.Round)
            onDrawBehind {
                rotate(scale.degrees(shown.value)) {
                    drawPath(needle, color)
                    drawPath(needle, color, style = edge)
                }
                drawCircle(hub, radius = w * 0.052f)
            }
        },
    )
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
