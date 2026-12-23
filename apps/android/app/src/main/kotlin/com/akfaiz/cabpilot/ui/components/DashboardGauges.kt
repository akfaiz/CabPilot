package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/*
 * The two large gauges of the dashboard: a ring of segments that light up, with the figure in the middle. Like the dials
 * on the map everything is a share of the gauge's size. A gauge that is hidden leaves its place empty.
 */

private fun speedRing(max: Int) = DialScale(max, step = 20, minorStep = 20, start = 130f, sweep = 280f)
private val RpmRing = DialScale(max = 3000, step = 1000, minorStep = 1000, start = 130f, sweep = 280f)
private const val SEGMENTS = 48

/** The share of a segment's step that is drawn; the rest is the gap to the next. */
private const val SEGMENT_FILL = 0.72f
private const val RING_WIDTH = 0.075f

private val Unlit = Color(0xFF1E3A50)

/** Over the limit, or past where the engine should run: the red for words on the navy is too pale for a whole ring. */
private val AlertRed = Color(0xFFFF5A50)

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

/** The segments of the ring, lit up to [share] of the scale. */
private fun DrawScope.segments(scale: DialScale, share: Float, lit: Color) {
    val step = scale.sweep / SEGMENTS
    val on = (share.coerceIn(0f, 1f) * SEGMENTS).roundToInt()
    for (index in 0 until SEGMENTS) {
        ringArc(if (index < on) lit else Unlit, scale.start + step * index, step * SEGMENT_FILL, inset = 0f, width = RING_WIDTH)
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

/** The speed, red over the road's limit, with the limit's sign under it. Without the speed the sign stands alone. */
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
            val lit = if (readings.overLimit) AlertRed else Cab.colors.accent
            val mark = limit?.let { ring.degrees(Display.dialValue(it.toFloat(), ring.max)) }
            val ink = Cab.colors.ink
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                Canvas(Modifier.fillMaxSize()) {
                    segments(ring, share, lit)
                    if (mark != null) ringArc(Color.White, mark - 0.8f, 1.6f, inset = -0.01f, width = 0.11f)
                }
                if (size.value >= NUMBERS_FROM_DP) RingNumbers(ring, size, every = 20) { it.toString() }
                val words = speedWords(readings)
                At(0.44f, size) { Text(words, style = dialText(size * (if (words.length > 2) 0.27f else 0.34f), FontWeight.Bold), color = if (readings.overLimit) AlertRed else ink, maxLines = 1, softWrap = false) }
                At(0.63f, size) { Text(stringResource(units.speedWord), style = dialText(size * 0.065f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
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
            val description = engineAndCoolantDescription(readings)
            val share by animateFloatAsState(Display.dialValue((rpm ?: 0).toFloat(), RpmRing.max) / RpmRing.max, tween(220), label = "rpmRing")
            val lit = if (rpm != null && rpm >= RpmTooFast.start) AlertRed else Cab.colors.accent
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                Canvas(Modifier.fillMaxSize()) {
                    segments(RpmRing, share, lit)
                    for ((range, color) in listOf(RpmBest to BestGreen, RpmTooFast to SignRed)) {
                        val from = RpmRing.degrees(range.start)
                        ringArc(color, from, RpmRing.degrees(range.endInclusive) - from, inset = RING_WIDTH + 0.01f, width = 0.018f)
                    }
                }
                if (size.value >= NUMBERS_FROM_DP) RingNumbers(RpmRing, size, every = 1000) { (it / 1000).toString() }
                At(0.44f, size) { Text(rpmWords(readings), style = dialText(size * 0.22f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
                At(0.61f, size) { Text(stringResource(R.string.unit_rpm), style = dialText(size * 0.065f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
                At(0.72f, size) { Coolant(readings, size * 0.075f, Cab.colors.ink, AlertRed) }
            }
        }
        if (gear) {
            val description = stringResource(R.string.map_gear_description, readings.gear)
            Box(
                Modifier.align(Alignment.BottomCenter).graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }
                    .face(CabShapes.button, Cab.colors.ink, elevation = OverlayElevation),
            ) {
                Text(readings.gear, Modifier.padding(horizontal = size * 0.07f, vertical = size * 0.02f), style = dialText(size * 0.13f, FontWeight.Bold), color = Cab.colors.card, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** What is in the tank and how far it goes, red while the game's low fuel warning is lit. */
@Composable
fun DashboardFuel(readings: Readings, fresh: Boolean, onOpen: () -> Unit) {
    if (!readings.shows(TelemetryWidget.FUEL)) return
    val range = readings.fuelRange?.let { stringResource(LocalUnits.current.longDistance, "%,d".format(it)) }
    FigurePill(fuelWords(readings), range, fuelDescription(readings), alert = readings.lowFuel, fresh = fresh, onClick = onOpen) { ink, size -> EnergyGlyph(readings.electric, ink, size) }
}

/** The speed the cruise control holds; nothing while it is off. */
@Composable
fun DashboardCruise(readings: Readings, fresh: Boolean) {
    val kmh = readings.cruise?.takeIf { readings.showsCruise } ?: return
    FigurePill(kmh.toString(), null, stringResource(LocalUnits.current.cruiseDescription, kmh.toString()), alert = false, fresh = fresh) { _, size -> CruiseGlyph(Cab.colors.accent, size) }
}
