package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.DashboardRed
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/*
 * The gauges of the digital dashboard: a ring of segments that light up, with the figure in the middle. Like the dials
 * on the map everything is a share of the gauge's size. A gauge that is hidden leaves its place empty.
 */

private fun speedRing(max: Int) = DialScale(max, step = 20, minorStep = 20, start = 130f, sweep = 280f)
private val RpmRing = DialScale(max = 3000, step = 1000, minorStep = 1000, start = 130f, sweep = 280f)
private const val SEGMENTS = 48

/** The share of a segment's step that is drawn; the rest is the gap to the next. */
private const val SEGMENT_FILL = 0.72f
private const val RING_WIDTH = 0.075f

private val SmallRing = DialScale(max = 1, step = 1, minorStep = 1, start = 145f, sweep = 250f)
private const val SMALL_SEGMENTS = 20
private const val SMALL_RING_WIDTH = 0.09f

/** Smaller than this the unit under a figure cannot be read; its picture says what it is. */
internal val SmallestWords = 8.dp

private val Unlit = Color(0xFF1E3A50)

/** Below this size the ring's numbers would be too small to read, and the figure in the middle says it anyway. */
private const val NUMBERS_FROM_DP = 220

/** Old values are dimmed, so a gauge that stopped never looks current. */
@Composable
internal fun gaugeVisibility(fresh: Boolean): State<Float> = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "dashboardFresh")

private fun DrawScope.ringArc(color: Color, from: Float, sweep: Float, inset: Float, width: Float) {
    val line = size.width * width
    val edge = size.width * inset + line / 2
    drawArc(color, from, sweep, useCenter = false, topLeft = Offset(edge, edge), size = Size(size.width - edge * 2, size.height - edge * 2), style = Stroke(line))
}

/** The [count] segments of the ring, lit up to [share] of the scale. */
private fun DrawScope.segments(scale: DialScale, share: Float, lit: Color, count: Int = SEGMENTS, width: Float = RING_WIDTH) {
    val step = scale.sweep / count
    val on = (share.coerceIn(0f, 1f) * count).roundToInt()
    for (index in 0 until count) {
        ringArc(if (index < on) lit else Unlit, scale.start + step * index, step * SEGMENT_FILL, inset = 0f, width = width)
    }
}

/** The numbers inside the ring. Laid out once per size, not with each new reading. */
@Composable
private fun RingNumbers(scale: DialScale, size: Dp, every: Int, words: (Int) -> String) {
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(size * 0.05f, FontWeight.SemiBold)
    val ink = Cab.colors.inkQuiet
    Box(
        Modifier.fillMaxSize().graphicsLayer().drawWithCache {
            val center = Offset(this.size.width / 2, this.size.height / 2)
            val labels = (0..scale.max step every).map { value ->
                val text = measurer.measure(words(value), style, maxLines = 1)
                val angle = Math.toRadians(scale.degrees(value.toFloat()).toDouble())
                text to center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (this.size.width * 0.365f) - Offset(text.size.width / 2f, text.size.height / 2f)
            }
            onDrawBehind { for ((text, topLeft) in labels) drawText(text, color = ink, topLeft = topLeft) }
        },
    )
}

/** The speed, red over the road's limit, with the odometer over it and the cruise control's set speed and the limit's sign under it. Without the speed the sign stands alone. */
@Composable
fun DashboardSpeed(readings: Readings, size: Dp, fresh: Boolean) {
    val visibility = gaugeVisibility(fresh)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    val ring = speedRing(units.speedDialMax)
    Box(Modifier.size(size)) {
        if (readings.shows(TelemetryWidget.SPEED)) {
            val description = speedDescription(readings)
            val share by animateFloatAsState(Display.dialValue((readings.speed ?: 0).toFloat(), ring.max) / ring.max, tween(220), label = "speedRing")
            val lit = if (readings.overLimit) DashboardRed else Cab.colors.accent
            val mark = limit?.let { ring.degrees(Display.dialValue(it.toFloat(), ring.max)) }
            val ink = Cab.colors.ink
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                Canvas(Modifier.fillMaxSize()) {
                    segments(ring, share, lit)
                    if (mark != null) ringArc(Color.White, mark - 0.8f, 1.6f, inset = -0.01f, width = 0.11f)
                }
                if (size.value >= NUMBERS_FROM_DP) RingNumbers(ring, size, every = 20) { it.toString() }
                val words = speedWords(readings)
                At(0.44f, size) { Text(words, style = dialText(size * (if (words.length > 2) 0.27f else 0.34f), FontWeight.Bold), color = if (readings.overLimit) DashboardRed else ink, maxLines = 1, softWrap = false) }
                At(0.61f, size) { Text(stringResource(units.speedWord), style = dialText(size * 0.065f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
            }
            // Never too small to read: there is room over the figure at every size.
            readings.odometer?.let { driven -> At(0.235f, size) { Odometer(driven, (size * 0.055f).coerceAtLeast(SmallestWords), visibility) } }
            readings.cruise?.takeIf { readings.showsCruise }?.let { cruise ->
                val set = stringResource(units.cruiseDescription, cruise.toString())
                At(0.705f, size) {
                    Row(
                        Modifier.graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = set },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(size * 0.02f),
                    ) {
                        CruiseGlyph(Cab.colors.accent, size * 0.085f)
                        Text(cruise.toString(), style = dialText(size * 0.08f, FontWeight.Bold), color = Cab.colors.accent, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
        limit?.let { LimitSign(it, size * 0.22f, Modifier.align(Alignment.BottomCenter), visibility) }
    }
}

/** The engine's speed with the gear under it: the ring turns red where the engine runs too fast. */
@Composable
fun DashboardEngine(readings: Readings, size: Dp, fresh: Boolean) {
    val visibility = gaugeVisibility(fresh)
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val gear = readings.shows(TelemetryWidget.GEAR)
    Box(Modifier.size(size)) {
        if (engine) {
            val rpm = readings.rpm
            val description = engineDescription(readings)
            val share by animateFloatAsState(Display.dialValue((rpm ?: 0).toFloat(), RpmRing.max) / RpmRing.max, tween(220), label = "rpmRing")
            val lit = if (rpm != null && rpm >= RpmTooFast.start) DashboardRed else Cab.colors.accent
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                Canvas(Modifier.fillMaxSize()) {
                    segments(RpmRing, share, lit)
                    for ((range, color) in listOf(RpmBest to BestGreen, RpmTooFast to DashboardRed)) {
                        val from = RpmRing.degrees(range.start)
                        ringArc(color, from, RpmRing.degrees(range.endInclusive) - from, inset = RING_WIDTH + 0.01f, width = 0.018f)
                    }
                }
                if (size.value >= NUMBERS_FROM_DP) RingNumbers(RpmRing, size, every = 1000) { (it / 1000).toString() }
                At(0.44f, size) { Text(rpmWords(readings), style = dialText(size * 0.22f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
                At(0.61f, size) { Text(stringResource(R.string.unit_rpm), style = dialText(size * 0.065f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
            }
        }
        if (gear) {
            val description = stringResource(R.string.map_gear_description, readings.gear)
            Box(
                Modifier.align(Alignment.BottomCenter).graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }
                    .face(CabShapes.button, Cab.colors.card, Cab.colors.edge, OverlayElevation),
            ) {
                Text(readings.gear, Modifier.padding(horizontal = size * 0.07f, vertical = size * 0.02f), style = dialText(size * 0.13f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A small gauge: the same ring in small, with where the game warns marked inside it. */
@Composable
internal fun DigitalInstrument(instrument: Instrument, words: InstrumentWords, size: Dp, electric: Boolean, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = gaugeVisibility(fresh)
    val share = animateFloatAsState(instrument.share ?: 0f, tween(220), label = "smallRing")
    val lit = if (instrument.alert) DashboardRed else Cab.colors.accent
    val ink = if (instrument.alert) DashboardRed else Cab.colors.ink
    val quiet = Cab.colors.inkQuiet
    Box(Modifier.size(size).clip(CircleShape).pressable(onClick).describedButton(words.description, onClick)) {
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }) {
            Canvas(Modifier.fillMaxSize()) {
                segments(SmallRing, share.value, lit, count = SMALL_SEGMENTS, width = SMALL_RING_WIDTH)
                for (zone in listOfNotNull(instrument.low?.let { 0f..it }, instrument.high?.let { it..1f })) {
                    ringArc(DashboardRed, SmallRing.start + SmallRing.sweep * zone.start, SmallRing.sweep * (zone.endInclusive - zone.start), inset = SMALL_RING_WIDTH + 0.02f, width = 0.03f)
                }
            }
            At(0.45f, size) { Text(words.figure, style = dialText(size * (if (words.figure.length > 4) 0.2f else 0.26f), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false) }
            val small = size * 0.13f
            if (words.unit != null && small >= SmallestWords) At(0.65f, size) { Text(words.unit, style = dialText(if (words.unit.length > 6) size * 0.115f else small), color = quiet, maxLines = 1, softWrap = false) }
            At(0.87f, size) { InstrumentGlyph(instrument.kind, electric, if (instrument.alert) DashboardRed else quiet, size * 0.22f) }
        }
    }
}

/** How far the truck has driven, by its own count. */
@Composable
private fun Odometer(driven: Int, size: Dp, visibility: State<Float>) {
    val figure = stringResource(LocalUnits.current.longDistance, "%,d".format(driven))
    val description = stringResource(R.string.odometer_description, figure)
    Text(
        figure,
        Modifier.graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description },
        style = dialText(size, FontWeight.SemiBold),
        color = Cab.colors.inkQuiet,
        maxLines = 1,
        softWrap = false,
    )
}
