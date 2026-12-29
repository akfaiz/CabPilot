package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.DashboardRed
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import kotlin.math.cos
import kotlin.math.sin

/*
 * The modern dashboard, as the screen behind the wheel of a new truck: a thin scale with a short pointer that trails
 * light behind it, the figure in the middle, and bars in place of the small dials. Like the dials on the map everything
 * is a share of the gauge's size. A gauge that is hidden leaves its place empty.
 */

private fun speedRing(max: Int) = DialScale(max, step = 20, minorStep = 5, start = 130f, sweep = 280f)
private val RpmRing = DialScale(max = RPM_MAX, step = 1000, minorStep = 250, start = 130f, sweep = 280f)

/** How high one bar of the small gauges is, with the room to the next. */
val ModernBarHeight = 30.dp

private const val RIM = 0.012f
private const val TRAIL_WIDTH = 0.055f

/** Below this size the ring's numbers would be too small to read, and the figure in the middle says it anyway. */
private const val NUMBERS_FROM_DP = 220

private fun DrawScope.ringArc(color: Color, from: Float, sweep: Float, inset: Float, width: Float) {
    val line = size.width * width
    val edge = size.width * inset + line / 2
    drawArc(color, from, sweep, useCenter = false, topLeft = Offset(edge, edge), size = Size(size.width - edge * 2, size.height - edge * 2), style = Stroke(line))
}

/**
 * The scale around a figure: lit up to the pointer, which stands at [share] of it, with the road's limit as a [mark] in
 * degrees and the engine's [bands] along the rim.
 */
@Composable
private fun PointerRing(scale: DialScale, share: State<Float>, lit: Color, mark: Float? = null, bands: List<Pair<ClosedFloatingPointRange<Float>, Color>> = emptyList()) {
    val rim = Cab.colors.line
    val quiet = Cab.colors.inkQuiet
    val ink = Cab.colors.ink
    Canvas(Modifier.fillMaxSize()) {
        ringArc(rim, scale.start, scale.sweep, inset = 0f, width = RIM)
        for ((range, color) in bands) {
            val from = scale.degrees(range.start)
            ringArc(color, from, scale.degrees(range.endInclusive) - from, inset = 0f, width = RIM * 1.4f)
        }
        val reached = scale.sweep * share.value.coerceIn(0f, 1f)
        trail(lit, scale.start, reached)
        for (value in 0..scale.max step scale.minorStep) {
            val major = value % scale.step == 0
            radial(if (major) ink else quiet, scale.degrees(value.toFloat()), from = if (major) 0.435f else 0.455f, to = 0.478f, width = if (major) 0.007f else 0.004f)
        }
        mark?.let { radial(LimitYellow, it, from = 0.425f, to = 0.5f, width = 0.016f) }
        radial(ink, scale.start + reached, from = 0.405f, to = 0.5f, width = 0.014f)
    }
}

/** The light behind the pointer: from nothing at the start of the scale to [color] where the pointer is. */
private fun DrawScope.trail(color: Color, start: Float, sweep: Float) {
    if (sweep <= 0f) return
    val end = sweep / 360f
    val brush = Brush.sweepGradient(0f to color.copy(alpha = 0.06f), end to color.copy(alpha = 0.85f), 1f to color.copy(alpha = 0.85f), center = center)
    val line = size.width * TRAIL_WIDTH
    val edge = size.width * (RIM + 0.008f) + line / 2
    // The gradient begins at three o'clock, so it is turned to where the scale does.
    rotate(start) {
        drawArc(brush, 0f, sweep, useCenter = false, topLeft = Offset(edge, edge), size = Size(size.width - edge * 2, size.height - edge * 2), style = Stroke(line))
    }
}

/** A line along the radius, between two shares of the gauge's size from its center. */
private fun DrawScope.radial(color: Color, degrees: Float, from: Float, to: Float, width: Float) = rotate(degrees) {
    drawLine(color, center + Offset(size.width * from, 0f), center + Offset(size.width * to, 0f), strokeWidth = size.width * width)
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
fun ModernSpeed(readings: Readings, size: Dp, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    val ring = speedRing(units.speedDialMax)
    Box(Modifier.size(size)) {
        if (readings.shows(TelemetryWidget.SPEED)) {
            val description = speedDescription(readings)
            val share = animateFloatAsState(Display.dialValue((readings.speed ?: 0).toFloat(), ring.max) / ring.max, tween(220), label = "speedRing")
            val lit = if (readings.overLimit) DashboardRed else Cab.colors.accent
            val mark = limit?.let { ring.degrees(Display.dialValue(it.toFloat(), ring.max)) }
            val ink = Cab.colors.ink
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                PointerRing(ring, share, lit, mark)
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

/** The gear in the ring of the engine's speed, with that speed in small figures under it, as the pointer says it already; it stands large where the gear is hidden. The ring turns red where the engine runs too fast. */
@Composable
fun ModernEngine(readings: Readings, size: Dp, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val gear = readings.shows(TelemetryWidget.GEAR)
    Box(Modifier.size(size)) {
        if (engine) {
            val rpm = readings.rpm
            val description = engineDescription(readings)
            val share = animateFloatAsState(Display.dialValue((rpm ?: 0).toFloat(), RpmRing.max) / RpmRing.max, tween(220), label = "rpmRing")
            val lit = if (rpm != null && rpm >= RpmTooFast.start) DashboardRed else Cab.colors.accent
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description }) {
                PointerRing(RpmRing, share, lit, bands = listOf(RpmBest to BestGreen, RpmTooFast to DashboardRed))
                if (size.value >= NUMBERS_FROM_DP) RingNumbers(RpmRing, size, every = 1000) { (it / 1000).toString() }
                val unit: @Composable (Modifier) -> Unit = { Text(stringResource(R.string.unit_rpm), it, style = dialText(size * 0.065f), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false) }
                if (gear) {
                    At(0.65f, size) {
                        Row(horizontalArrangement = Arrangement.spacedBy(size * 0.02f)) {
                            Text(rpmWords(readings), Modifier.alignByBaseline(), style = dialText(size * 0.1f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
                            unit(Modifier.alignByBaseline())
                        }
                    }
                } else {
                    At(0.44f, size) { Text(rpmWords(readings), style = dialText(size * 0.22f, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false) }
                    At(0.61f, size) { unit(Modifier) }
                }
            }
        }
        if (gear) {
            val description = stringResource(R.string.map_gear_description, readings.gear)
            At(0.44f, size) {
                Text(
                    readings.gear,
                    Modifier.graphicsLayer { alpha = visibility.value }.clearAndSetSemantics { contentDescription = description },
                    style = dialText(size * (if (readings.gear.length > 3) 0.2f else 0.26f), FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false,
                )
            }
        }
    }
}

/** How far the truck has driven, by its own count. */
@Composable
internal fun Odometer(driven: Int, size: Dp, visibility: State<Float>) {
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

/** The small gauges as bars, one under the other: the picture, how full, and the figure. The bars are as long as each other. */
@Composable
internal fun ModernInstruments(instruments: List<ShownInstrument>, electric: Boolean, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = 4.dp)) {
        val row = minOf(ModernBarHeight, maxHeight / instruments.size.coerceAtLeast(1))
        Column(Modifier.fillMaxSize(), Arrangement.Center) {
            for (bar in instruments) BarRow(bar, row, electric, Modifier.graphicsLayer { alpha = visibility.value })
        }
    }
}

@Composable
private fun BarRow(bar: ShownInstrument, height: Dp, electric: Boolean, modifier: Modifier) {
    val instrument = bar.instrument
    val share = animateFloatAsState(instrument.share ?: 0f, tween(220), label = "modernBar")
    val lit = if (instrument.alert) DashboardRed else Cab.colors.accent
    val ink = if (instrument.alert) DashboardRed else Cab.colors.ink
    val track = Cab.colors.line
    Row(
        modifier.fillMaxWidth().height(height).clip(CabShapes.inner).pressable(bar.onClick).describedButton(bar.words.description, bar.onClick),
        horizontalArrangement = Arrangement.spacedBy(height * 0.35f),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        InstrumentGlyph(instrument.kind, electric, if (instrument.alert) DashboardRed else Cab.colors.inkQuiet, height * 0.68f)
        Canvas(Modifier.weight(1f).fillMaxHeight()) {
            val line = size.height * 0.2f
            val y = size.height / 2
            // Round ends reach half the line's width past where it is drawn to.
            fun x(at: Float) = line / 2 + (size.width - line) * at
            drawLine(track, Offset(x(0f), y), Offset(x(1f), y), line, StrokeCap.Round)
            if (instrument.share != null) drawLine(lit, Offset(x(0f), y), Offset(x(share.value), y), line, StrokeCap.Round)
            for (zone in listOfNotNull(instrument.low?.let { 0f..it }, instrument.high?.let { it..1f })) {
                drawLine(DashboardRed, Offset(x(zone.start), y + line * 1.2f), Offset(x(zone.endInclusive), y + line * 1.2f), line * 0.4f)
            }
        }
        Row(Modifier.width(height * 2.4f), horizontalArrangement = Arrangement.spacedBy(height * 0.12f, Alignment.End)) {
            Text(bar.words.figure, Modifier.alignByBaseline(), style = dialText(height * 0.6f, FontWeight.SemiBold), color = ink, maxLines = 1, softWrap = false)
            // A tank has a sign for its unit already; what else it says is in the details.
            bar.words.unit?.takeIf { instrument.kind.widget !in Tanks }?.let {
                Text(it, Modifier.alignByBaseline(), style = dialText(height * 0.42f).copy(textAlign = TextAlign.End), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A figure of the trip, straight on the screen like the bars: a quiet picture, the figure, and what it is about. */
@Composable
internal fun ModernFigure(figures: List<PillFigure>, words: String?, description: String, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = freshVisibility(fresh)
    FigureRow(
        figures, words,
        Modifier.clip(CabShapes.inner).pressable(onClick).describedButton(description, onClick).heightIn(min = 32.dp).padding(horizontal = 6.dp).graphicsLayer { alpha = visibility.value },
        gap = 8.dp,
    ) { one, said ->
        one.glyph(if (one.alert) DashboardRed else Cab.colors.inkQuiet, 20.dp)
        if (one.figure != null) {
            Text(one.figure, style = TabularNumbers.copy(fontSize = 18.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold), color = if (one.alert) DashboardRed else Cab.colors.ink, maxLines = 1, softWrap = false)
        }
        if (said != null) Text(said, style = CabType.caption, color = if (one.alert) DashboardRed else Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
