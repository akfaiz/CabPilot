package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/*
 * The retro dashboard: dials in chrome rims with black faces and needles, and smaller ones for the fuel and the times
 * left. Their colors are their own, as on an instrument, and everything is a share of the dial's size.
 */

private val Face = Color(0xFF1B1A18)
private val Cream = Color(0xFFF3EAD0)
private val CreamQuiet = Color(0xFFD8CDAF)
private val NeedleOrange = Color(0xFFE5512A)
private val LampDark = Color(0xFF4A1C16)
private val LampLit = Color(0xFFFF3B30)

/** The road's limit on the scale: no other color of the dial, so it is told from the needle over it. */
private val LimitYellow = Color(0xFFF2C230)

/** Light from the top left on polished metal. */
internal val Chrome = Brush.linearGradient(
    0f to Color(0xFFFBFAF5), 0.48f to Color(0xFF9FA39C), 0.54f to Color(0xFF6C716B), 1f to Color(0xFFD9DBD4),
)

private fun speedFace(max: Int) = DialScale(max, step = 20, minorStep = 5, start = 145f, sweep = 250f)
private val RpmFace = DialScale(max = 3000, step = 500, minorStep = 100, start = 145f, sweep = 250f)
private val FuelFace = DialScale(max = 100, step = 50, minorStep = 25, start = 200f, sweep = 140f)

/** The longest a time left is on its dial, in hours of game time: past it the needle rests at the end. */
private const val BREAK_MINUTES = 5 * 60
private const val SLEEP_MINUTES = 11 * 60

private fun DrawScope.rim() {
    val r = size.width / 2
    // The shadow stays inside the dial: a dimmed dial is drawn as a layer, which is cut at its bounds.
    drawCircle(Color(0x66000000), r * 0.975f, center + Offset(0f, r * 0.02f))
    drawCircle(Chrome, r * 0.98f)
    drawCircle(Color(0xFF54584F), r * 0.89f)
    drawCircle(Face, r * 0.87f)
}

private fun DrawScope.point(degrees: Float, share: Float): Offset {
    val angle = Math.toRadians(degrees.toDouble())
    return center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (size.width * share)
}

private fun DrawScope.faceArc(color: Color, scale: DialScale, range: ClosedFloatingPointRange<Float>, share: Float, width: Float) {
    val radius = size.width * share
    drawArc(
        color, scale.degrees(range.start), scale.degrees(range.endInclusive) - scale.degrees(range.start), useCenter = false,
        topLeft = center - Offset(radius, radius), size = Size(radius * 2, radius * 2), style = Stroke(size.width * width),
    )
}

/** The face with its ticks and numbers, a [mark] at its edge, and the stretch from it to [over] in red. The words are laid out once per size, not with each new reading. */
@Composable
private fun RetroScale(scale: DialScale, size: Dp, bands: List<Pair<ClosedFloatingPointRange<Float>, Color>> = emptyList(), mark: Float? = null, over: Float? = null, words: (Int) -> String) {
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(size * 0.078f, FontWeight.SemiBold)
    Box(
        Modifier.fillMaxSize().graphicsLayer().drawWithCache {
            val labels = (0..scale.max step scale.step).map { value ->
                val text = measurer.measure(words(value), style, maxLines = 1)
                val angle = Math.toRadians(scale.degrees(value.toFloat()).toDouble())
                val reach = (abs(cos(angle)) * text.size.width / 2 + abs(sin(angle)) * text.size.height * 0.35).toFloat()
                val radius = this.size.width * 0.33f - reach
                text to Offset(this.size.width / 2 + cos(angle).toFloat() * radius - text.size.width / 2f, this.size.height / 2 + sin(angle).toFloat() * radius - text.size.height / 2f)
            }
            // A wedge outside the ticks, past where the needle reaches.
            val wedge = mark?.let {
                val degrees = scale.degrees(it)
                Path().apply {
                    for ((turn, share) in listOf(-4f to 0.435f, 4f to 0.435f, 0f to 0.385f)) {
                        val at = Math.toRadians((degrees + turn).toDouble())
                        val x = this@drawWithCache.size.width * (0.5f + cos(at).toFloat() * share)
                        val y = this@drawWithCache.size.width * (0.5f + sin(at).toFloat() * share)
                        if (isEmpty) moveTo(x, y) else lineTo(x, y)
                    }
                    close()
                }
            }
            onDrawBehind {
                rim()
                if (mark != null && over != null && over > mark) faceArc(LampLit, scale, mark..over, share = 0.405f, width = 0.05f)
                for ((range, color) in bands) faceArc(color, scale, range, share = 0.405f, width = 0.03f)
                for (value in 0..scale.max step scale.minorStep) {
                    val degrees = scale.degrees(value.toFloat())
                    val major = value % scale.step == 0
                    drawLine(Cream, point(degrees, 0.42f), point(degrees, if (major) 0.36f else 0.39f), strokeWidth = this.size.width * (if (major) 0.015f else 0.007f))
                }
                if (wedge != null) drawPath(wedge, LimitYellow)
                for ((text, topLeft) in labels) drawText(text, color = Cream, topLeft = topLeft)
            }
        },
    )
}

/** The needle: it glides to each new reading, with a short tail past the hub. */
@Composable
private fun RetroNeedle(scale: DialScale, value: Float) {
    val shown = animateFloatAsState(Display.dialValue(value, scale.max), tween(220), label = "retroNeedle")
    Canvas(Modifier.fillMaxSize()) {
        val w = size.width
        rotate(scale.degrees(shown.value)) {
            val needle = Path().apply {
                moveTo(w * 0.42f, w * 0.489f)
                lineTo(w * 0.89f, w * 0.496f)
                lineTo(w * 0.89f, w * 0.504f)
                lineTo(w * 0.42f, w * 0.511f)
                close()
            }
            drawPath(needle, NeedleOrange)
        }
        drawCircle(Color(0xFF0E0D0C), radius = w * 0.062f)
        drawCircle(Chrome, radius = w * 0.036f)
    }
}

/** A dial that says [description] to a screen reader, dimmed by [visibility] where the figures are old. */
@Composable
private fun RetroDial(size: Dp, description: String, visibility: State<Float>, onClick: (() -> Unit)? = null, content: @Composable BoxScope.() -> Unit) {
    val said = Modifier.clearAndSetSemantics {
        contentDescription = description
        if (onClick != null) {
            role = Role.Button
            onClick { onClick(); true }
        }
    }
    val pressed = if (onClick == null) Modifier else Modifier.clip(CircleShape).clickable(onClick = onClick)
    Box(Modifier.size(size).then(pressed).then(said)) {
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = 0.35f + 0.65f * visibility.value }, content = content)
    }
}

/** The speed on a needle, the road's limit marked on the scale with what is over it in red, a lamp lit then too, and the odometer. */
@Composable
fun RetroSpeed(readings: Readings, size: Dp, fresh: Boolean) {
    if (!readings.shows(TelemetryWidget.SPEED)) return
    val visibility = gaugeVisibility(fresh)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    val face = speedFace(units.speedDialMax)
    RetroDial(size, speedDescription(readings), visibility) {
        RetroScale(
            face, size,
            mark = limit?.let { Display.dialValue(it.toFloat(), face.max) },
            over = readings.speed?.takeIf { readings.overLimit }?.let { Display.dialValue(it.toFloat(), face.max) },
        ) { it.toString() }
        At(0.62f, size) { Text(stringResource(units.speedWord), style = dialText(size * 0.052f), color = CreamQuiet, maxLines = 1, softWrap = false) }
        At(0.69f, size) {
            Box(Modifier.size(size * (if (readings.overLimit) 0.075f else 0.055f)).background(if (readings.overLimit) LampLit else LampDark, CircleShape).border(size * 0.008f, Color(0xFF8C9088), CircleShape))
        }
        readings.odometer?.let { km ->
            At(0.775f, size) {
                Row(
                    Modifier.background(Color.Black, RoundedCornerShape(size * 0.015f)).padding(size * 0.01f),
                    horizontalArrangement = Arrangement.spacedBy(size * 0.005f),
                ) {
                    for (digit in "%06d".format(km % 1_000_000)) {
                        Box(Modifier.size(size * 0.052f, size * 0.082f).background(Color(0xFF2B2926), RoundedCornerShape(size * 0.008f)), contentAlignment = Alignment.Center) {
                            Text(digit.toString(), style = dialText(size * 0.058f, FontWeight.SemiBold), color = Cream)
                        }
                    }
                }
            }
        }
        RetroNeedle(face, (readings.speed ?: 0).toFloat())
    }
}

/** The engine's speed in hundreds, with where it runs best and too fast, and the gear in a window under the hub. */
@Composable
fun RetroEngine(readings: Readings, size: Dp, fresh: Boolean) {
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val gear = readings.shows(TelemetryWidget.GEAR)
    if (!engine && !gear) return
    val visibility = gaugeVisibility(fresh)
    val description = if (engine) engineAndCoolantDescription(readings) else stringResource(R.string.map_gear_description, readings.gear)
    RetroDial(size, description, visibility) {
        if (engine) {
            RetroScale(RpmFace, size, bands = listOf(RpmBest to BestGreen, RpmTooFast to SignRed)) { (it / 100).toString() }
            At(0.62f, size) { Text(stringResource(R.string.rpm_scale_hundreds), style = dialText(size * 0.052f), color = CreamQuiet, maxLines = 1, softWrap = false) }
            At(0.86f, size) { Coolant(readings, size * 0.068f, CreamQuiet, LampLit) }
            RetroNeedle(RpmFace, (readings.rpm ?: 0).toFloat())
        } else {
            Canvas(Modifier.fillMaxSize()) { rim() }
        }
        if (gear) {
            At(0.74f, size) {
                Box(Modifier.background(Cream, RoundedCornerShape(size * 0.025f)).padding(horizontal = size * 0.045f, vertical = size * 0.008f)) {
                    Text(readings.gear, style = dialText(size * 0.11f, FontWeight.Bold), color = Face, maxLines = 1, softWrap = false)
                }
            }
        }
    }
}

/** A small dial: [needle] is how far along its half ring, [red] the stretch to worry about, both from 0 to 1. */
@Composable
private fun SmallDial(size: Dp, description: String, fresh: Boolean, needle: Float?, red: ClosedFloatingPointRange<Float>, figure: String, words: String?, onClick: (() -> Unit)?, glyph: (@Composable () -> Unit)? = null) {
    val visibility = gaugeVisibility(fresh)
    RetroDial(size, description, visibility, onClick) {
        Canvas(Modifier.fillMaxSize()) {
            rim()
            val scale = FuelFace
            faceArc(Color(0xFF45413A), scale, 0f..scale.max.toFloat(), share = 0.34f, width = 0.045f)
            faceArc(SignRed, scale, red.start * scale.max..red.endInclusive * scale.max, share = 0.34f, width = 0.045f)
            for (value in 0..scale.max step scale.minorStep) {
                val degrees = scale.degrees(value.toFloat())
                drawLine(Cream, point(degrees, 0.38f), point(degrees, 0.3f), strokeWidth = this.size.width * 0.018f)
            }
            if (needle != null) {
                val degrees = scale.degrees(needle.coerceIn(0f, 1f) * scale.max)
                drawLine(NeedleOrange, center, point(degrees, 0.31f), strokeWidth = this.size.width * 0.028f)
            }
            drawCircle(Chrome, radius = this.size.width * 0.055f)
        }
        if (glyph != null) At(0.36f, size) { glyph() }
        At(0.68f, size) { Text(figure, style = dialText(size * 0.15f, FontWeight.Bold), color = Cream, maxLines = 1, softWrap = false) }
        if (words != null) At(0.81f, size) { Text(words, style = dialText(size * 0.085f), color = CreamQuiet, maxLines = 1, softWrap = false) }
    }
}

/** The tank on a small dial, with how far it goes; the whole lower half turns to warning while the game's lamp is lit. */
@Composable
fun RetroFuel(readings: Readings, size: Dp, fresh: Boolean, onOpen: () -> Unit) {
    if (!readings.shows(TelemetryWidget.FUEL)) return
    val range = readings.fuelRange?.let { stringResource(LocalUnits.current.longDistance, "%,d".format(it)) }
    SmallDial(
        size, fuelDescription(readings), fresh, readings.fuelPercent?.let { it / 100f }, red = 0f..if (readings.lowFuel) 0.35f else 0.15f,
        figure = fuelWords(readings), words = range, onClick = onOpen,
    ) { EnergyGlyph(readings.electric, if (readings.lowFuel) LampLit else Cream, size * 0.13f) }
}

/** The times left to the break and the sleep, a small dial each or one where they are the same. */
@Composable
fun RetroRests(readings: Readings, size: Dp, fresh: Boolean, onOpen: (RestTimes) -> Unit) {
    if (readings.restsMerged) {
        readings.breakMinutes?.let { RetroRest(RestTimes.BOTH, it, BREAK_MINUTES, R.string.unit_break_sleep, size, fresh, onOpen) }
        return
    }
    readings.breakMinutes?.takeIf { readings.showsBreak }?.let { RetroRest(RestTimes.BREAK, it, BREAK_MINUTES, R.string.unit_break, size, fresh, onOpen) }
    readings.sleepMinutes?.takeIf { readings.showsSleep }?.let { RetroRest(RestTimes.SLEEP, it, SLEEP_MINUTES, R.string.unit_sleep, size, fresh, onOpen) }
}

@Composable
private fun RetroRest(times: RestTimes, minutes: Int, most: Int, name: Int, size: Dp, fresh: Boolean, onOpen: (RestTimes) -> Unit) {
    val value = restWords(minutes)
    val label = stringResource(name)
    SmallDial(
        size, "$label $value", fresh, minutes.toFloat() / most, red = 0f..60f / most, figure = value, words = null,
        onClick = { onOpen(times) },
    ) { RestTimesGlyph(times, if (Display.restIsDue(minutes)) LampLit else Cream, size * (if (times == RestTimes.BOTH) 0.11f else 0.14f)) }
}

/** The limit's sign, [size] wide: the dial itself only marks it. */
@Composable
fun RetroLimit(readings: Readings, size: Dp, fresh: Boolean) {
    val limit = readings.limit?.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) } ?: return
    LimitSign(limit, size, Modifier, gaugeVisibility(fresh))
}
