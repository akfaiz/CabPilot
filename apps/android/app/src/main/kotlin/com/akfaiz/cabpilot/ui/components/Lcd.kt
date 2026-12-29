package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.CabColors
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.theme.WithColors
import kotlin.math.pow

/*
 * The readings on the glass of a segment display, for the LCD layout: dark segments on grey-green by day, lit ones on dark glass
 * by night, and those that are off show faintly. As in PanelReadings.kt the sizes are those at the usual size, scaled together.
 */

/** The colors of the display. [ghost] and [redGhost] are parts that are off. */
internal class LcdColors(val glass: Color, val rim: Color, val lit: Color, val ghost: Color, val red: Color, val redGhost: Color) {
    fun ink(alert: Boolean) = if (alert) red else lit
}

private val LcdDay = LcdColors(glass = Color(0xFFD2DDD5), rim = Color(0xFFAEBDB3), lit = Color(0xFF15241E), ghost = Color(0xFFC5D1C8), red = Color(0xFFA9141C), redGhost = Color(0xFFDCC7C2))
private val LcdNight = LcdColors(glass = Color(0xFF07151F), rim = Color(0xFF1D3A4C), lit = Color(0xFF4BE6CE), ghost = Color(0xFF0E2733), red = Color(0xFFFF7A6E), redGhost = Color(0xFF2B1A22))

internal val Lcd: LcdColors @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) LcdNight else LcdDay

/**
 * The colors of the whole cards that stand on glass, so that what is drawn on them needs to know nothing of it. What is chosen, as the
 * lanes to take, is on a darker ground.
 */
private fun onGlass(lcd: LcdColors, quiet: Color, chosen: Color) = CabColors(
    page = lcd.glass, card = lcd.glass, edge = lcd.rim, soft = lcd.ghost, ink = lcd.lit, inkQuiet = quiet, line = lcd.rim,
    accent = lcd.lit, onAccent = lcd.glass, accentSoft = chosen, onAccentSoft = lcd.lit, danger = lcd.red, dangerSoft = lcd.redGhost,
)

private val OnGlassDay = onGlass(LcdDay, quiet = Color(0xFF3F5148), chosen = Color(0xFFADBEB3))
private val OnGlassNight = onGlass(LcdNight, quiet = Color(0xFF35A896), chosen = Color(0xFF15444A))

/**
 * A card that tells something over the map: a [Panel] and, in the LCD layout, the glass of a display on it with colors of its own.
 * [content] is told how wide the [frame] around the glass is, 0 without one, to take it off its own margins: a card is as large in every layout.
 */
@Composable
internal fun CardFace(shape: RoundedCornerShape, modifier: Modifier = Modifier, frame: Dp = if (LocalSmallOverlay.current) 3.dp else 5.dp, content: @Composable (frame: Dp) -> Unit) {
    if (LocalFigureStyle.current != FigureStyle.LCD) return Panel(modifier, shape = shape, elevation = OverlayElevation) { content(0.dp) }
    val inner = RoundedCornerShape(with(LocalDensity.current) { shape.topStart.toPx(Size.Zero, this).toDp() } - frame)
    val colors = if (LocalDarkTheme.current) OnGlassNight else OnGlassDay
    Panel(modifier, shape = shape, elevation = OverlayElevation) {
        Box(Modifier.glass(frame, inner), propagateMinConstraints = true) {
            WithColors(colors) { CompositionLocalProvider(LocalInk provides colors.ink) { content(frame) } }
        }
    }
}

/** A figure on a [CardFace], on one line: its numbers are in segments on the glass, as large as the words of [style] would be. */
@Composable
internal fun Figure(text: String, style: TextStyle, modifier: Modifier = Modifier, color: Color = LocalInk.current) {
    if (LocalFigureStyle.current != FigureStyle.LCD) return Text(text, modifier, style = style, color = color, maxLines = 1, softWrap = false)
    val size = with(LocalDensity.current) { style.fontSize.toDp() }
    // The room words have over them, which the drawn digits would lack. A unit beside small numbers is nearly as large as they are, to be read.
    SegmentWords(text, size * 0.82f, color, Lcd.ghost, modifier.padding(top = size * 0.14f), units = if (style.fontSize.value < 20f) 0.92f else 0.7f)
}

/** Three digits, and beside them the limit's sign over the unit and the set speed. */
private val SpeedWidth = 174.dp
private val SpeedDigits = 72.dp
private val BesideWidth = 43.dp
private val SignBeside = 38.dp
private val SignAlone = 56.dp

private val EngineWidth = 68.dp
private val TankWidth = 72.dp

/** The engine's bars are too thin to tell apart on a narrower display. */
private val WidthWithBars = 200.dp

/** Between two parts, with a line in the middle. */
private val PartGap = 16.dp

/** The card around the glass, and the room on the glass. */
private val Frame = 6.dp
private val SideInset = 10.dp
private val EndInset = 8.dp

private val BodyHeight = 76.dp
private val BarsHeight = 36.dp
private val BarsGap = 7.dp

private const val RPM_MAX = 3000
private const val RPM_BAR = 100
private const val TANK_PARTS = 8

/** The readings on their display, without those the driver hid, and no display at all where none is left. */
@Composable
internal fun LcdReadings(readings: Readings, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier, dials: Modifier, share: Float) {
    val speed = readings.shows(TelemetryWidget.SPEED)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val bars = readings.shows(TelemetryWidget.ENGINE)
    val engine = bars || readings.shows(TelemetryWidget.GEAR)
    val fuel = readings.shows(TelemetryWidget.FUEL)
    val parts = listOfNotNull(if (speed) SpeedWidth else SignAlone.takeIf { limit != null }, EngineWidth.takeIf { engine }, TankWidth.takeIf { fuel })
    if (parts.isEmpty()) return
    val partsWidth = parts.fold(0.dp) { sum, part -> sum + part } + PartGap * (parts.size - 1)
    val inner = if (bars) maxOf(partsWidth, WidthWithBars) else partsWidth
    val height = (Frame + EndInset) * 2 + BodyHeight + if (bars) BarsHeight + BarsGap else 0.dp
    FittedReadings(inner + (Frame + SideInset) * 2, height, share, fresh, modifier) { scale, visibility ->
        Panel(dials, elevation = OverlayElevation) {
            Column(
                Modifier.glass(Frame * scale, RoundedCornerShape(13.dp)).padding(horizontal = SideInset * scale, vertical = EndInset * scale).width(inner * scale),
                verticalArrangement = Arrangement.spacedBy(BarsGap * scale),
            ) {
                if (bars) RisingBars(readings, scale, visibility)
                Row(Modifier.fillMaxWidth().height(BodyHeight * scale), verticalAlignment = Alignment.CenterVertically) {
                    if (speed) SpeedDisplay(readings, limit, scale, visibility, Modifier.weight(1f))
                    else if (limit != null) LimitSign(limit, SignAlone * scale, Modifier, visibility, elevation = 0.dp)
                    if (engine) {
                        if (speed || limit != null) PartLine(scale)
                        EngineDisplay(readings, scale, visibility, if (speed) Modifier.width(EngineWidth * scale) else Modifier.weight(1f))
                    }
                    if (fuel) {
                        if (parts.size > 1) PartLine(scale)
                        TankDisplay(readings, scale, visibility, onFuel, Modifier.width(TankWidth * scale))
                    }
                }
            }
        }
    }
}

/** The glass of a display in a card, [frame] from its edge; nothing around nothing. */
@Composable
internal fun Modifier.glass(frame: Dp, shape: Shape): Modifier = paddingUnlessEmpty(frame, frame).clip(shape).background(Lcd.glass).border(1.dp, Lcd.rim, shape)

@Composable
private fun PartLine(scale: Float) {
    Box(Modifier.width(PartGap * scale).fillMaxHeight(), contentAlignment = Alignment.Center) { Spacer(Modifier.width(1.dp).fillMaxHeight().background(Lcd.rim)) }
}

/** The engine's speed as bars that rise with it, red where it runs too fast, with a line under those where it runs best. */
@Composable
private fun RisingBars(readings: Readings, scale: Float, visibility: State<Float>) {
    val description = engineDescription(readings)
    val reach = animateFloatAsState(Display.dialValue((readings.rpm ?: 0).toFloat(), RPM_MAX), tween(220), label = "lcdBars")
    val lcd = Lcd
    Canvas(Modifier.fillMaxWidth().height(BarsHeight * scale).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }) {
        val count = RPM_MAX / RPM_BAR
        // The last bar ends at the edge.
        val place = size.width / (count - 0.27f)
        val bar = place * 0.73f
        for (index in 0 until count) {
            val value = index * RPM_BAR
            val fast = value >= RpmTooFast.start
            val color = if (value < reach.value) lcd.ink(fast) else if (fast) lcd.redGhost else lcd.ghost
            val high = size.height * (0.2f + 0.64f * (index / (count - 1f)).pow(1.5f))
            drawRect(color, Offset(place * index, size.height * 0.86f - high), Size(bar, high))
        }
        val from = place * RpmBest.start / RPM_BAR
        val to = place * RpmBest.endInclusive / RPM_BAR - (place - bar)
        drawRect(lcd.lit, Offset(from, size.height * 0.93f), Size(to - from, size.height * 0.07f))
    }
}

/** The speed in large digits, and beside it the road's [limit], the unit and the speed the cruise control holds. */
@Composable
private fun SpeedDisplay(readings: Readings, limit: Int?, scale: Float, visibility: State<Float>, modifier: Modifier) {
    val description = speedDescription(readings)
    val cruise = readings.cruise.takeIf { readings.showsCruise }
    Row(modifier.fillMaxHeight(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SegmentDigits(
            speedWords(readings), SpeedDigits * scale, Lcd.ink(readings.overLimit), Lcd.ghost,
            Modifier.clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
            places = 3, thickness = 0.115f, gap = 0.07f,
        )
        Column(Modifier.width(BesideWidth * scale).fillMaxHeight(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.SpaceBetween) {
            // Each keeps its place while another has nothing to show.
            Box(Modifier.size(SignBeside * scale)) { if (limit != null) LimitSign(limit, SignBeside * scale, Modifier, visibility, elevation = 0.dp) }
            Text(
                stringResource(LocalUnits.current.speedWord),
                Modifier.clearAndSetSemantics {}.graphicsLayer { alpha = visibility.value },
                style = dialText(11.5.dp * scale, FontWeight.SemiBold), color = Lcd.lit, maxLines = 1, softWrap = false,
            )
            Box(Modifier.height(16.dp * scale), contentAlignment = Alignment.Center) {
                if (cruise != null) {
                    val said = stringResource(LocalUnits.current.cruiseDescription, cruise.toString())
                    Row(
                        Modifier.clearAndSetSemantics { contentDescription = said }.graphicsLayer { alpha = visibility.value },
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp * scale),
                    ) {
                        CruiseGlyph(Lcd.lit, 14.dp * scale)
                        Text(cruise.toString(), style = dialText(12.5.dp * scale, FontWeight.Bold), color = Lcd.lit, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
    }
}

/** The gear over the engine's speed in digits; the one of them that is shown alone stands in the middle over what it is. */
@Composable
private fun EngineDisplay(readings: Readings, scale: Float, visibility: State<Float>, modifier: Modifier) {
    val gear = readings.shows(TelemetryWidget.GEAR)
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val description = stringResource(R.string.map_gear_description, readings.gear)
    val lcd = Lcd
    // With the engine's speed shown its bars say both.
    val spoken = Modifier.clearAndSetSemantics { if (!engine) contentDescription = description }
    Column(
        modifier.fillMaxHeight().then(spoken).graphicsLayer { alpha = visibility.value },
        verticalArrangement = if (gear && engine) Arrangement.SpaceBetween else Arrangement.spacedBy(8.dp * scale, Alignment.CenterVertically),
    ) {
        if (gear) {
            val letters = readings.gear.takeWhile { !it.isDigit() }
            Row(Modifier.padding(top = (if (engine) 4.dp else 0.dp) * scale), horizontalArrangement = Arrangement.spacedBy(4.dp * scale)) {
                if (letters.isNotEmpty()) Text(letters, Modifier.alignByBaseline(), style = dialText(29.dp * scale, FontWeight.Bold), color = lcd.lit, maxLines = 1, softWrap = false)
                SegmentDigits(readings.gear.drop(letters.length), 28.dp * scale, lcd.lit, lcd.ghost, Modifier.alignByBaseline(), places = 2)
            }
        }
        if (engine) Row(Modifier.padding(bottom = (if (gear) 2.dp else 0.dp) * scale), horizontalArrangement = Arrangement.spacedBy(2.dp * scale)) {
            val digits = readings.rpm?.toString() ?: "–"
            SegmentDigits(digits, 15.dp * scale, lcd.lit, lcd.ghost, Modifier.alignByBaseline(), places = 4)
            Text(stringResource(R.string.unit_rpm), Modifier.alignByBaseline(), style = dialText(10.dp * scale, FontWeight.SemiBold), color = lcd.lit, maxLines = 1, softWrap = false)
        } else {
            Text(stringResource(R.string.widget_gear), style = dialText(12.dp * scale, FontWeight.SemiBold), color = lcd.lit, maxLines = 1, softWrap = false)
        }
    }
}

/** What is in the tank, in parts of how full that is, and how far it goes. No parts from a PC that does not send how much the tank holds. */
@Composable
private fun TankDisplay(readings: Readings, scale: Float, visibility: State<Float>, onClick: () -> Unit, modifier: Modifier) {
    val percent = readings.fuelPercent
    val lcd = Lcd
    val ink = lcd.ink(readings.fuelAlert)
    Box(modifier.fillMaxHeight().clip(CabShapes.inner).describedButton(fuelDescription(readings), onClick).pressable(onClick), contentAlignment = Alignment.CenterStart) {
        Column(Modifier.fillMaxWidth().graphicsLayer { alpha = visibility.value }, verticalArrangement = Arrangement.spacedBy(8.dp * scale)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp * scale)) {
                EnergyGlyph(readings.electric, ink, 20.dp * scale)
                // Litres and kWh are a longer word than a share.
                SegmentWords(fuelWords(readings), (if (percent == null) 14.dp else 18.dp) * scale, ink, lcd.ghost, places = if (percent == null) 1 else 3)
            }
            if (percent != null) Canvas(Modifier.fillMaxWidth().height(11.dp * scale)) {
                val full = Display.tankParts(percent, TANK_PARTS)
                val gap = 1.8.dp.toPx() * scale
                val part = (size.width - gap * (TANK_PARTS - 1)) / TANK_PARTS
                for (index in 0 until TANK_PARTS) drawRect(if (index < full) ink else lcd.ghost, Offset((part + gap) * index, 0f), Size(part, size.height))
            }
            readings.fuelRange?.let { range ->
                Text(stringResource(LocalUnits.current.longDistance, "%,d".format(range)), style = dialText(13.dp * scale, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** Words with every number in them in segments, such as "10h 04m"; without a number they are only words. Their numbers are [height] high, and the first has [places] at least. [units] is how large the words are beside them. */
@Composable
internal fun SegmentWords(words: String, height: Dp, ink: Color, ghost: Color, modifier: Modifier = Modifier, places: Int = 1, units: Float = 0.7f) {
    val runs = segmentRuns(words)
    Row(modifier.clearAndSetSemantics { contentDescription = words }) {
        for ((index, run) in runs.withIndex()) {
            if (run.first().isDigit()) {
                SegmentDigits(run, height, ink, ghost, Modifier.alignByBaseline(), places = if (index == 0) places else 1)
            } else {
                // A point in a number stands close, a unit a little apart, and a space parts two times.
                val start = if (index > 0 && run.any { it.isLetter() || it == '%' }) height * 0.12f else 0.dp
                val end = if (index < runs.lastIndex && run.last().isWhitespace()) height * 0.3f else 0.dp
                Text(
                    run.trim(), Modifier.alignByBaseline().padding(start = start, end = end),
                    style = dialText(height * (if (runs.size == 1) 1.1f else if (run.length == 1 && !run[0].isLetter() && run != "%") 1f else units), FontWeight.Bold), color = ink, maxLines = 1, softWrap = false,
                )
            }
        }
    }
}

/** [words] cut into its numbers and what stands between them. */
internal fun segmentRuns(words: String): List<String> = Regex("[0-9]+|[^0-9]+").findAll(words).map { it.value }.toList()

/** Which segments are lit, from the top clockwise a to f and g in the middle. A dash of any kind is the middle one, and what a display cannot show is blank. */
internal fun litSegments(char: Char): String = when (char) {
    '0' -> "abcdef"
    '1' -> "bc"
    '2' -> "abdeg"
    '3' -> "abcdg"
    '4' -> "bcfg"
    '5' -> "acdfg"
    '6' -> "acdefg"
    '7' -> "abc"
    '8' -> "abcdefg"
    '9' -> "abcdfg"
    '-', '–' -> "g"
    else -> ""
}

/** How far the top of a digit leans over its foot, as a share of its height. */
private const val LEAN = 0.0875f

/**
 * [digits] at the right of a display of [places], each digit half as wide as it is high and leaning a little. The [thickness] of a segment
 * and the [gap] between two digits are shares of the [height].
 */
@Composable
internal fun SegmentDigits(digits: String, height: Dp, ink: Color, ghost: Color, modifier: Modifier = Modifier, places: Int = digits.length, thickness: Float = 0.135f, gap: Float = 0.15f) {
    val count = maxOf(places, digits.length)
    if (count == 0) return
    val shown = digits.padStart(count)
    val width = height * (count * 0.5f + (count - 1) * gap + LEAN)
    Spacer(
        // It stands on the line of the words beside it.
        modifier.layout { measurable, constraints ->
            val placeable = measurable.measure(constraints)
            layout(placeable.width, placeable.height, mapOf(FirstBaseline to placeable.height, LastBaseline to placeable.height)) { placeable.place(0, 0) }
        }.size(width, height).drawWithCache {
            val on = Path()
            val off = Path()
            val high = size.height
            for ((index, char) in shown.withIndex()) {
                val lit = litSegments(char)
                for (segment in "abcdefg") (if (segment in lit) on else off).segment(segment, index * high * (0.5f + gap), high, high * thickness)
            }
            onDrawBehind {
                drawPath(off, ghost)
                drawPath(on, ink)
            }
        },
    )
}

/** Adds one segment, a bar with pointed ends, of the digit at [left]. */
private fun Path.segment(name: Char, left: Float, high: Float, thick: Float) {
    val half = thick / 2
    val apart = thick * 0.12f
    val right = left + high / 2
    val middle = high / 2
    fun corners(vararg points: Pair<Float, Float>) {
        for ((index, point) in points.withIndex()) {
            val (x, y) = point
            val leaning = x + (high - y) * LEAN
            if (index == 0) moveTo(leaning, y) else lineTo(leaning, y)
        }
        close()
    }
    fun across(y: Float) {
        val from = left + half + apart
        val to = right - half - apart
        corners(from to y, from + half to y - half, to - half to y - half, to to y, to - half to y + half, from + half to y + half)
    }
    fun down(x: Float, top: Float, bottom: Float) {
        val from = top + apart
        val to = bottom - apart
        corners(x to from, x + half to from + half, x + half to to - half, x to to, x - half to to - half, x - half to from + half)
    }
    when (name) {
        'a' -> across(half)
        'b' -> down(right - half, half, middle)
        'c' -> down(right - half, middle, high - half)
        'd' -> across(high - half)
        'e' -> down(left + half, middle, high - half)
        'f' -> down(left + half, half, middle)
        'g' -> across(middle)
    }
}
