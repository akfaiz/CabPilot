package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import kotlin.math.PI
import kotlin.math.pow
import kotlin.math.sin

/*
 * The VFD dashboard: everything on one black glass, as on a vacuum fluorescent display. The engine's speed is bars that climb along a
 * curve, under it the speed in large segments with the gear in a frame, and under that the small gauges in blocks. What is off shows faintly.
 * Each part is sized by its own room, and a thin line parts it from the one above.
 */

/** What is lit and what is off, by color. The words between are in the ink of the dashboard's colors. */
internal val VfdLit = Color(0xFF6FF5DC)
internal val VfdOff = Color(0xFF0C1D1E)
internal val VfdAmber = Color(0xFFFF9F3A)
internal val VfdAmberOff = Color(0xFF1F1509)
private val VfdGreen = Color(0xFF7DFF8A)
private val VfdGreenOff = Color(0xFF10230F)
internal val VfdRed = Color(0xFFFF4538)
internal val VfdRedOff = Color(0xFF220C0B)
private val VfdWarnOff = Color(0xFF5A1A16)
private val VfdCurve = Color(0xFF51666A)

/** The corners of what has a frame on the display. */
internal val VfdShape = RoundedCornerShape(6.dp)

/** A line along the top, to what stands above. */
@Composable
internal fun Modifier.vfdRule(): Modifier {
    val line = Cab.colors.line
    return drawBehind { drawRect(line, size = Size(size.width, 1.5.dp.toPx())) }
}

private const val BAR_RPM = 50
private const val BARS = RPM_MAX / BAR_RPM

/** Where the bars stand, and how high the lowest and the highest are, as shares of the height. */
private const val BARS_FOOT = 0.859f
private const val BARS_LEAST = 0.128f
private const val BARS_CLIMB = 0.609f

/** How high the bar [at] this place is, as a share of the height: it climbs as an engine's power does and is level at the end. */
private fun barHeight(at: Float): Float = BARS_LEAST + BARS_CLIMB * sin(((at + 4f) / 50f).coerceAtMost(1f) * PI.toFloat() / 2f).pow(1.6f)

/** The engine's speed: bars under a curve with the hundreds along it, green where it runs best and red where it runs too fast, and the figure over them. */
@Composable
fun VfdEngine(readings: Readings, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val description = stringResource(R.string.map_rpm_description, rpmWords(readings))
    BoxWithConstraints(Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }) {
        VfdBars(readings.rpm ?: 0, minOf(maxHeight * 0.07f, maxWidth * 0.036f, 22.dp))
        // In the corner that the bars leave free.
        val digits = minOf(maxHeight * 0.147f, maxWidth * 0.06f)
        Row(Modifier.offset(x = maxWidth * 0.17f, y = maxHeight * 0.064f), horizontalArrangement = Arrangement.spacedBy(digits * 0.2f)) {
            val fast = (readings.rpm ?: 0) >= RpmTooFast.start
            SegmentDigits(readings.rpm?.toString() ?: "–", digits, if (fast) VfdRed else VfdLit, if (fast) VfdRedOff else VfdOff, Modifier.alignByBaseline(), places = 4)
            Text(stringResource(R.string.unit_rpm), Modifier.alignByBaseline(), style = dialText(digits * 0.5f), color = Cab.colors.ink, maxLines = 1, softWrap = false)
        }
        val note = minOf(maxHeight * 0.058f, 18.dp)
        if (note >= SmallestWords) Text(stringResource(R.string.rpm_scale_hundreds), Modifier.offset(y = maxHeight * 0.885f), style = dialText(note), color = Cab.colors.ink, maxLines = 1, softWrap = false)
    }
}

@Composable
private fun VfdBars(rpm: Int, words: Dp) {
    val reach = animateFloatAsState(Display.dialValue(rpm.toFloat(), RPM_MAX), tween(220), label = "vfdBars")
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(words, FontWeight.SemiBold)
    val ink = Cab.colors.ink
    Spacer(
        Modifier.fillMaxSize().drawWithCache {
            val foot = size.height * BARS_FOOT
            // The last bar ends at the edge.
            val place = size.width / (BARS - 0.27f)
            val bar = place * 0.73f
            val slant = size.height * 0.01f
            val bars = List(BARS) { index ->
                val left = place * index
                val top = foot - size.height * barHeight(index.toFloat())
                Path().apply {
                    moveTo(left, foot)
                    lineTo(left, top + slant)
                    lineTo(left + bar, top)
                    lineTo(left + bar, foot)
                    close()
                }
            }
            fun curveAt(index: Float) = foot - size.height * (barHeight(index) + 0.032f)
            val curve = Path().apply {
                for (index in 0..BARS) if (index == 0) moveTo(0f, curveAt(0f)) else lineTo((place * index).coerceAtMost(size.width), curveAt(index.toFloat()))
            }
            val numbers = if (words < SmallestWords) emptyList() else (0..RPM_MAX step 500).map { value ->
                val text = measurer.measure((value / 100).toString(), style, maxLines = 1)
                val index = value.toFloat() / BAR_RPM
                // Clear of the curve at both ends of the number, as it climbs under it.
                val left = (place * index - text.size.width / 2f).coerceIn(0f, (size.width - text.size.width).coerceAtLeast(0f))
                val line = curveAt((left + text.size.width) / place)
                Triple(text, Offset(left, (line - text.size.height).coerceAtLeast(0f)), if (value >= RpmTooFast.start) VfdRed else ink)
            }
            onDrawBehind {
                for ((index, path) in bars.withIndex()) {
                    val value = (index * BAR_RPM).toFloat()
                    val on = value < reach.value
                    val color = when {
                        value >= RpmTooFast.start -> if (on) VfdRed else VfdRedOff
                        value >= RpmBest.start && value < RpmBest.endInclusive -> if (on) VfdGreen else VfdGreenOff
                        else -> if (on) VfdLit else VfdOff
                    }
                    drawPath(path, color)
                }
                drawPath(curve, VfdCurve, style = Stroke(1.5.dp.toPx()))
                for ((text, at, color) in numbers) drawText(text, color = color, topLeft = at)
            }
        },
    )
}

/** The size the row of the speed is drawn for. */
private const val SPEED_WIDTH = 768f
private const val SPEED_HEIGHT = 192f

/** The speed in large segments, beside it the road's limit over the unit, the set speed over the odometer, and at the end the gear in its frame. [ruled] where something stands above. */
@Composable
fun VfdSpeed(readings: Readings, fresh: Boolean, ruled: Boolean) {
    val visibility = freshVisibility(fresh)
    val speed = readings.shows(TelemetryWidget.SPEED)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    BoxWithConstraints(Modifier.fillMaxSize().then(if (ruled) Modifier.vfdRule() else Modifier), contentAlignment = Alignment.Center) {
        val unit = minOf(maxWidth / SPEED_WIDTH, maxHeight / SPEED_HEIGHT)
        Row(Modifier.fillMaxWidth().height(unit * 152), Arrangement.spacedBy(unit * 24), Alignment.CenterVertically) {
            if (speed) {
                val description = speedDescription(readings)
                val over = readings.overLimit
                SegmentDigits(
                    speedWords(readings), unit * 150, if (over) VfdRed else VfdLit, if (over) VfdRedOff else VfdOff,
                    Modifier.clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
                    places = 3, thickness = 0.12f, gap = 0.2f,
                )
                Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.SpaceBetween) {
                    // The unit keeps its place on a road without a limit.
                    Box(Modifier.size(unit * 84)) { if (limit != null) LimitSign(limit, unit * 84, Modifier, visibility, elevation = 0.dp) }
                    Text(
                        stringResource(units.speedWord), Modifier.clearAndSetSemantics {}.graphicsLayer { alpha = visibility.value },
                        style = dialText(maxOf(unit * 26, SmallestWords), FontWeight.SemiBold), color = Cab.colors.ink, maxLines = 1, softWrap = false,
                    )
                }
            } else if (limit != null) {
                LimitSign(limit, unit * 140, Modifier, visibility, elevation = 0.dp)
            }
            Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(unit * 26)) {
                Box(Modifier.height(unit * 42), contentAlignment = Alignment.CenterStart) { if (readings.showsCruise) readings.cruise?.let { VfdCruise(it, unit, visibility) } }
                // Too small to read, it is left out.
                if (speed && unit * 20 >= SmallestWords) readings.odometer?.let { Odometer(it, unit * 20, visibility) }
            }
            if (readings.shows(TelemetryWidget.GEAR)) VfdGear(readings.gear, unit, visibility)
        }
    }
}

@Composable
private fun VfdCruise(cruise: Int, unit: Dp, visibility: State<Float>) {
    val description = stringResource(LocalUnits.current.cruiseDescription, cruise.toString())
    Row(
        Modifier.clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
        Arrangement.spacedBy(unit * 10), Alignment.CenterVertically,
    ) {
        CruiseGlyph(VfdGreen, unit * 38)
        SegmentDigits(cruise.toString(), unit * 38, VfdGreen, VfdOff, places = 2)
    }
}

/** The gear in amber: its letter first and the number at the end, so neither moves. */
@Composable
private fun VfdGear(gear: String, unit: Dp, visibility: State<Float>) {
    val description = stringResource(R.string.map_gear_description, gear)
    Box(
        Modifier.width(unit * 144).fillMaxHeight().clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }.border(2.dp, VfdAmber, VfdShape),
        contentAlignment = Alignment.Center,
    ) {
        SegmentDigits(gear.take(1) + gear.drop(1).padStart(2), unit * 58, VfdAmber, VfdAmberOff)
    }
}

/** The size a small gauge is drawn for, and the least width that lets three stand side by side. */
private const val GAUGE_WIDTH = 257f
private const val GAUGE_HEIGHT = 62f
private val GaugeLeast = 130.dp
private const val BLOCKS = 12

/** The small gauges side by side, three or, in little width, two in a row. [ruled] where something stands above. */
@Composable
internal fun VfdInstruments(instruments: List<ShownInstrument>, electric: Boolean, fresh: Boolean, ruled: Boolean) {
    if (instruments.isEmpty()) return
    val visibility = freshVisibility(fresh)
    BoxWithConstraints(Modifier.fillMaxSize().then(if (ruled) Modifier.vfdRule() else Modifier)) {
        val across = if (maxWidth / 3 >= GaugeLeast) 3 else 2
        val rows = instruments.chunked(across)
        val top = maxHeight * 0.07f
        val width = maxWidth / across
        val height = minOf((maxHeight - top) / rows.size, width * 0.5f)
        val unit = minOf(width / GAUGE_WIDTH, height / GAUGE_HEIGHT)
        Column(Modifier.fillMaxSize().padding(top = top), verticalArrangement = Arrangement.SpaceEvenly) {
            for (row in rows) Row(Modifier.fillMaxWidth().height(height)) {
                for (gauge in row) VfdGauge(gauge, electric, unit, Modifier.width(width).graphicsLayer { alpha = visibility.value })
            }
        }
    }
}

/** A small gauge: its picture, blocks for how full, with a red line under those where the game warns, and the figure. */
@Composable
private fun VfdGauge(gauge: ShownInstrument, electric: Boolean, unit: Dp, modifier: Modifier) {
    val instrument = gauge.instrument
    val share = animateFloatAsState(instrument.share ?: 0f, tween(220), label = "vfdBlocks")
    val lit = if (instrument.alert) VfdRed else VfdLit
    val quiet = if (instrument.alert) VfdRed else Cab.colors.ink
    Row(
        modifier.fillMaxHeight().clip(CabShapes.inner).pressable(gauge.onClick).describedButton(gauge.words.description, gauge.onClick).padding(horizontal = unit * 4),
        Arrangement.spacedBy(unit * 8), Alignment.CenterVertically,
    ) {
        InstrumentGlyph(instrument.kind, electric, quiet, unit * 30)
        Spacer(
            Modifier.weight(1f).height(unit * 30).drawBehind {
                if (instrument.share == null) return@drawBehind
                val place = size.width / (BLOCKS - 0.24f)
                val block = place * 0.76f
                val high = size.height * 0.68f
                for (index in 0 until BLOCKS) {
                    val at = (index + 0.5f) / BLOCKS
                    val warns = instrument.low?.let { at < it } == true || instrument.high?.let { at > it } == true
                    drawRect(if (at <= share.value) lit else if (warns) VfdWarnOff else VfdOff, Offset(place * index, 0f), Size(block, high))
                    if (warns) drawRect(VfdRed, Offset(place * index, size.height * 0.84f), Size(block, size.height * 0.1f))
                }
            },
        )
        // A tank has a sign for its unit already; what else it says is in the details.
        val said = gauge.words.unit?.takeIf { instrument.kind.widget !in Tanks }?.let { "${gauge.words.figure} $it" } ?: gauge.words.figure
        val units = maxOf(16f / 26f, SmallestWords / (unit * 26))
        Box(Modifier.width(unit * 100)) { SegmentWords(said, unit * 26, lit, Color.Transparent, units = units, quiet = quiet) }
    }
}
