package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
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
import com.akfaiz.cabpilot.ui.theme.Cab
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

/*
 * The cockpit dashboard, as the main display of an airliner: the speed and the engine's speed on tapes that run behind a window with the
 * figure, at each side of the map, and where the truck is headed on one along the map's top. Its colors mean what they do there: green is
 * as it should be, cyan is what the driver set, magenta the way to go and red a limit.
 */

internal val CockpitGreen = Color(0xFF3FE07A)
internal val CockpitCyan = Color(0xFF4BD3FF)
internal val CockpitMagenta = Color(0xFFFF62D8)
internal val CockpitRed = Color(0xFFFF4A3D)
internal val CockpitRedDark = Color(0xFF7D2720)
internal val TapeGround = Color(0xFF20262D)

/** The corners of what has a frame in the cockpit. */
internal val CockpitShape = RoundedCornerShape(4.dp)

/** The sizes the tapes are drawn for, with what stands beside them; the tape itself takes the height that is left. */
private const val SPEED_WIDTH = 176f
private const val ENGINE_WIDTH = 128f
private const val TAPES_HEIGHT = 300f
private const val HEAD = 48f
private const val FOOT = 46f

/** From the edge of the screen in: where the tape begins and ends, the band along it, and the window over it with its point. */
private const val TAPE_FROM = 4f
private const val TAPE_TO = 116f
private const val BAND_TO = 128f
private const val WINDOW_TO = 96f
private const val WINDOW_POINT = 112f
private const val WINDOW_HALF = 34f

/** A tape with a line at every [step], a longer one at every [long] and a number at every [numbered], up to [last]; two lines are [apart]. */
private class TapeScale(val step: Int, val long: Int, val numbered: Int, val apart: Float, val last: Int)

private val SpeedTape = TapeScale(step = 5, long = 10, numbered = 20, apart = 26f, last = 200)
private val EngineTape = TapeScale(step = 100, long = 500, numbered = 500, apart = 21f, last = RPM_MAX)

/** Draws on a tape, whichever side of the screen it is at: [unit] is in pixels, and [y] is where a value stands. */
private class OnTape(private val draw: DrawScope, val unit: Float, private val atLeft: Boolean, val y: (Float) -> Float) {
    val height get() = draw.size.height

    fun x(fromEdge: Float) = if (atLeft) fromEdge * unit else draw.size.width - fromEdge * unit

    fun rect(from: Float, to: Float, top: Float, bottom: Float, color: Color) {
        if (bottom > top) draw.drawRect(color, Offset(minOf(x(from), x(to)), top), Size((to - from) * unit, bottom - top))
    }

    fun path(vararg points: Pair<Float, Float>) = Path().apply {
        for ((index, point) in points.withIndex()) if (index == 0) moveTo(x(point.first), point.second) else lineTo(x(point.first), point.second)
        close()
    }

    fun outline(path: Path, color: Color, width: Float) = draw.drawPath(path, color, style = Stroke(width))
}

/** A tape that runs behind its window as the [value] changes. [band] draws along it, [mark] over that, also past its ends. */
@Composable
private fun Tape(value: Int?, scale: TapeScale, unit: Dp, atLeft: Boolean, figure: String, figureSize: Dp, alert: Boolean, modifier: Modifier, band: OnTape.() -> Unit, mark: OnTape.() -> Unit = {}) {
    val shown = animateFloatAsState((value ?: 0).toFloat(), tween(220), label = "tape")
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(unit * 23)
    val ink = Cab.colors.ink
    val numbered = unit * 23 >= SmallestWords
    Box(modifier) {
        Spacer(
            Modifier.fillMaxSize().drawWithCache {
                val u = unit.toPx()
                val line = maxOf(2 * u, 1.dp.toPx())
                val numbers = if (!numbered) emptyMap() else (0..scale.last step scale.numbered).associateWith { measurer.measure(it.toString(), style, maxLines = 1) }
                onDrawBehind {
                    val now = shown.value
                    val middle = size.height / 2
                    val tape = OnTape(this, u, atLeft) { middle - (it - now) / scale.step * scale.apart * u }
                    clipRect {
                        tape.rect(TAPE_FROM, TAPE_TO, 0f, size.height, TapeGround)
                        // Without a value the tape is blank, as nothing is known to stand at the window.
                        if (value != null) {
                            tape.band()
                            for (at in 0..scale.last step scale.step) {
                                val y = tape.y(at.toFloat())
                                if (y < -unit.toPx() * 20 || y > size.height + unit.toPx() * 20) continue
                                val long = if (at % scale.long == 0) 18f else 10f
                                tape.rect(TAPE_TO - long, TAPE_TO, y - line / 2, y + line / 2, ink)
                                val number = numbers[at] ?: continue
                                val x = tape.x(TAPE_TO - 28)
                                drawText(number, ink, Offset(if (atLeft) x - number.size.width else x, y - number.size.height / 2f))
                            }
                        }
                    }
                    if (value != null) tape.mark()
                    val half = WINDOW_HALF * u
                    val point = 13 * u
                    val window = tape.path(
                        1f to middle - half, WINDOW_TO to middle - half, WINDOW_TO to middle - point, WINDOW_POINT to middle,
                        WINDOW_TO to middle + point, WINDOW_TO to middle + half, 1f to middle + half,
                    )
                    drawPath(window, Color.Black)
                    tape.outline(window, ink, maxOf(2.5f * u, 1.5.dp.toPx()))
                }
            },
        )
        Box(Modifier.align(if (atLeft) Alignment.CenterStart else Alignment.CenterEnd).width(unit * WINDOW_TO), contentAlignment = Alignment.Center) {
            SignText(figure, figureSize, unit * (WINDOW_TO - 12), if (alert) CockpitRed else ink)
        }
    }
}

/**
 * The speed at the left of the map: over its tape the set speed and the limit's sign, under it the unit and the odometer. What is faster than
 * the road allows is striped red along the tape, and the set speed has its mark there. Without the speed the sign stands alone.
 */
@Composable
internal fun CockpitSpeed(readings: Readings, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val units = LocalUnits.current
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val cruise = readings.cruise.takeIf { readings.showsCruise }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (!readings.shows(TelemetryWidget.SPEED)) {
            if (limit != null) LimitSign(limit, minOf(maxWidth * 0.8f, maxHeight), Modifier.align(Alignment.Center), visibility, elevation = 0.dp)
            return@BoxWithConstraints
        }
        val unit = minOf(maxWidth / SPEED_WIDTH, maxHeight / TAPES_HEIGHT)
        Column(Modifier.width(unit * SPEED_WIDTH).fillMaxHeight()) {
            Row(Modifier.fillMaxWidth().height(unit * HEAD), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { if (cruise != null) SetSpeed(cruise, unit, Modifier.graphicsLayer { alpha = visibility.value }) }
                if (limit != null) LimitSign(limit, unit * 44, Modifier, visibility, elevation = 0.dp)
            }
            val description = speedDescription(readings)
            Tape(
                readings.speed, SpeedTape, unit, atLeft = true, speedWords(readings), unit * 54, readings.overLimit,
                Modifier.weight(1f).fillMaxWidth().clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
                band = { if (limit != null) stripes(y(limit.toFloat())) },
                mark = {
                    // One that is out of sight waits at the end of the tape.
                    if (cruise != null) {
                        val at = y(cruise.toFloat()).coerceIn(0f, height)
                        val half = 13 * this.unit
                        outline(path(130f to at, 143f to at - half, 154f to at - half, 154f to at + half, 143f to at + half), CockpitCyan, 3 * this.unit)
                    }
                },
            )
            Column(Modifier.height(unit * FOOT).graphicsLayer { alpha = visibility.value }, verticalArrangement = Arrangement.Center) {
                val word = maxOf(unit * 17, SmallestWords)
                Text(stringResource(units.speedWord), Modifier.clearAndSetSemantics {}, style = dialText(word), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
                // Too small to read, it is left out.
                if (unit * 15 >= SmallestWords) readings.odometer?.let { Odometer(it, unit * 15, visibility) }
            }
        }
    }
}

/** Red and white along the tape from the limit at [from] up. */
private fun OnTape.stripes(from: Float) {
    val stripe = 14 * unit
    rect(TAPE_TO, BAND_TO, 0f, from, Color.White)
    var bottom = from
    // From where they come into sight, however far below the limit is.
    if (bottom > height) bottom -= floor((bottom - height) / (stripe * 2)) * stripe * 2
    while (bottom > 0) {
        rect(TAPE_TO, BAND_TO, bottom - stripe, bottom, CockpitRed)
        bottom -= stripe * 2
    }
}

/** The set speed of the cruise control. */
@Composable
private fun SetSpeed(cruise: Int, unit: Dp, modifier: Modifier) {
    val description = stringResource(LocalUnits.current.cruiseDescription, cruise.toString())
    Row(modifier.clearAndSetSemantics { contentDescription = description }, Arrangement.spacedBy(unit * 8), Alignment.CenterVertically) {
        CruiseGlyph(CockpitCyan, unit * 30)
        Text(cruise.toString(), style = dialText(unit * 29, FontWeight.Bold), color = CockpitCyan, maxLines = 1, softWrap = false)
    }
}

/** The engine's speed at the right of the map, with the gear over its tape: green along it where the engine runs best, red where it runs too fast. Without it the gear stands alone. */
@Composable
internal fun CockpitEngine(readings: Readings, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val gear = readings.shows(TelemetryWidget.GEAR)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val unit = minOf(maxWidth / ENGINE_WIDTH, maxHeight / TAPES_HEIGHT)
        if (!readings.shows(TelemetryWidget.ENGINE)) {
            if (gear) CockpitGear(readings.gear, unit * 54, unit * ENGINE_WIDTH, Modifier.align(Alignment.Center).graphicsLayer { alpha = visibility.value })
            return@BoxWithConstraints
        }
        Column(Modifier.align(Alignment.CenterEnd).width(unit * ENGINE_WIDTH).fillMaxHeight()) {
            Box(Modifier.fillMaxWidth().height(unit * HEAD), contentAlignment = Alignment.CenterEnd) {
                if (gear) CockpitGear(readings.gear, unit * 34, unit * ENGINE_WIDTH, Modifier.graphicsLayer { alpha = visibility.value })
            }
            val description = stringResource(R.string.map_rpm_description, rpmWords(readings))
            Tape(
                readings.rpm, EngineTape, unit, atLeft = false, readings.rpm?.toString() ?: "–", unit * 34, (readings.rpm ?: 0) >= RpmTooFast.start,
                Modifier.weight(1f).fillMaxWidth().clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
                band = {
                    rect(TAPE_TO, BAND_TO, y(RpmBest.endInclusive), y(RpmBest.start), CockpitGreen)
                    rect(TAPE_TO, BAND_TO, y(RpmTooFast.endInclusive), y(RpmTooFast.start), CockpitRed)
                },
            )
            Box(Modifier.fillMaxWidth().height(unit * FOOT), contentAlignment = Alignment.CenterEnd) {
                Text(stringResource(R.string.unit_rpm), Modifier.clearAndSetSemantics {}, style = dialText(maxOf(unit * 17, SmallestWords)), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
            }
        }
    }
}

@Composable
private fun CockpitGear(gear: String, size: Dp, room: Dp, modifier: Modifier) {
    val description = stringResource(R.string.map_gear_description, gear)
    SignText(gear, size, room, CockpitGreen, modifier.clearAndSetSemantics { contentDescription = description })
}

/** How far around the whole tape of the heading reaches for one of its heights, and how long it takes to turn, as the map does. */
private const val DEGREE = 0.21f
private const val TURN_MS = 280

/** Which way the truck is headed, in degrees clockwise from north, on a tape as wide as the map; blank while that is not known. */
@Composable
internal fun HeadingTape(bearing: Double?, fresh: Boolean, modifier: Modifier = Modifier) {
    val visibility = freshVisibility(fresh)
    val turned = remember { Animatable(bearing?.toFloat() ?: 0f) }
    LaunchedEffect(bearing) { if (bearing != null) turned.animateTo(shortestTurn(turned.value, bearing.toFloat()), tween(TURN_MS, easing = LinearEasing)) }
    val heading = bearing?.let { headingDegrees(it) }
    val description = heading?.let { stringResource(R.string.map_heading_description, it) }
    val corners = mapOf(0 to stringResource(R.string.heading_north), 90 to stringResource(R.string.heading_east), 180 to stringResource(R.string.heading_south), 270 to stringResource(R.string.heading_west))
    val ink = Cab.colors.ink
    val quiet = Cab.colors.inkQuiet
    val ground = Cab.colors.soft
    val measurer = rememberTextMeasurer(cacheSize = 16)
    BoxWithConstraints(modifier.fillMaxSize().clearAndSetSemantics { if (description != null) contentDescription = description }) {
        val high = maxHeight
        val style = dialText(high * 0.48f, FontWeight.Bold)
        Spacer(
            Modifier.fillMaxSize().drawWithCache {
                val degree = size.height * DEGREE
                val line = maxOf(size.height * 0.05f, 1.dp.toPx())
                val words = (0 until 360 step 30).associateWith { measurer.measure(corners[it] ?: it.toString(), style, maxLines = 1) }
                onDrawBehind {
                    drawRect(ground)
                    val middle = size.width / 2
                    if (heading != null) clipRect {
                        val now = turned.value
                        // A little past both ends, for the numbers that are only half in sight.
                        val reach = middle / degree + 10
                        for (step in ceil((now - reach) / 5).toInt()..floor((now + reach) / 5).toInt()) {
                            val x = middle + (step * 5 - now) * degree
                            val long = size.height * if (step % 2 == 0) 0.3f else 0.17f
                            drawRect(quiet, Offset(x - line / 2, size.height - long), Size(line, long), alpha = visibility.value)
                            val at = (step * 5).mod(360)
                            val word = words[at] ?: continue
                            drawText(word, if (at in corners) ink else quiet, Offset(x - word.size.width / 2f, size.height * 0.08f), alpha = visibility.value)
                        }
                    }
                    // It points at the truck, under the middle of the tape.
                    val point = Path().apply {
                        moveTo(middle - size.height * 0.26f, size.height)
                        lineTo(middle + size.height * 0.26f, size.height)
                        lineTo(middle, size.height * 1.3f)
                        close()
                    }
                    drawPath(point, ink)
                }
            },
        )
        Box(Modifier.align(Alignment.Center).width(high * 1.75f).height(high * 0.8f).background(Color.Black).border(1.5.dp, ink), contentAlignment = Alignment.Center) {
            Text(heading?.let { "%03d".format(it) } ?: "–", Modifier.graphicsLayer { alpha = visibility.value }, style = dialText(high * 0.56f, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
        }
    }
}

/** A bearing as whole degrees, 0 to 359. */
internal fun headingDegrees(bearing: Double): Int = bearing.roundToInt().mod(360)

/** The angle that stands for [to] and is nearest to [from], so that a tape never runs the long way around past north. */
internal fun shortestTurn(from: Float, to: Float): Float {
    val turn = (to - from).mod(360f)
    return from + if (abs(turn) > 180f) turn - 360f else turn
}
