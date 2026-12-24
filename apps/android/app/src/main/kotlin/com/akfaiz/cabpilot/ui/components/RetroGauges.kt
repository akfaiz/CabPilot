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
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/*
 * The retro dashboard, as in a long-nosed American truck: ivory dials with black needles in chrome rims, two large and up
 * to six small. Their colors are their own, as on an instrument, and everything is a share of the dial's size.
 */

private val Face = Color(0xFFF7F0DD)
private val Ink = Color(0xFF1F1A15)
private val InkQuiet = Color(0xFF61574A)

/** The face, darker towards the shade of the rim. */
private val FaceEdge = Color(0xFFDDCFAE)

/** Neither the red nor the green of a scale, so it is seen over both. An edge of the face's color parts it from the ticks and numbers. */
private val NeedleBlack = Color(0xFF14110E)

/** The road's limit on the scale: no other color of the dial, so it is told from the needle over it and from what is red past it. */
private val LimitBlue = Color(0xFF1C62B8)

/** The track of a small scale. */
private val Track = Color(0xFFD3C5A4)

/** Words and pictures of what the game warns of. */
private val AlertInk = Color(0xFFB91C1C)
private val CruiseGreen = Color(0xFF17703E)
private val OdometerDigit = Color(0xFFF3EAD0)
private val LampLit = Color(0xFFFF3B30)
private val LampDark = Color(0xFF4A1C16)

/** Light from the top left on polished metal. */
internal val Chrome = Brush.linearGradient(
    0f to Color(0xFFFBFAF5), 0.48f to Color(0xFF9FA39C), 0.54f to Color(0xFF6C716B), 1f to Color(0xFFD9DBD4),
)

private fun speedFace(max: Int) = DialScale(max, step = 20, minorStep = 5, start = 145f, sweep = 250f)
private val RpmFace = DialScale(max = 3000, step = 500, minorStep = 100, start = 145f, sweep = 250f)
private val SmallFace = DialScale(max = 100, step = 50, minorStep = 25, start = 165f, sweep = 210f)

/** A sign in a corner the round dial leaves free is this share of it, and larger where there is [SignSpare] beside it. */
private const val SIGN_SIZE = 0.15f
private const val SIGN_SPARE_SHARE = 0.6f
private val SignSpare = 14.dp

private fun DrawScope.rim() {
    val r = size.width / 2
    // The shadow stays inside the dial: a dimmed dial is drawn as a layer, which is cut at its bounds.
    drawCircle(Color(0x66000000), r * 0.975f, center + Offset(0f, r * 0.02f))
    drawCircle(Chrome, r * 0.98f)
    drawCircle(Color(0xFF54584F), r * 0.89f)
    drawCircle(Brush.radialGradient(0.7f to Face, 1f to FaceEdge, radius = r * 0.87f), r * 0.87f)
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
private fun DialFace(scale: DialScale, size: Dp, bands: List<Pair<ClosedFloatingPointRange<Float>, Color>> = emptyList(), mark: Float? = null, over: Float? = null, words: (Int) -> String) {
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
                    drawLine(Ink, point(degrees, 0.42f), point(degrees, if (major) 0.36f else 0.39f), strokeWidth = this.size.width * (if (major) 0.015f else 0.007f))
                }
                if (wedge != null) drawPath(wedge, LimitBlue)
                for ((text, topLeft) in labels) drawText(text, color = Ink, topLeft = topLeft)
            }
        },
    )
}

/** The needle: it glides to each new reading, with a short tail past the hub. */
@Composable
private fun Needle(scale: DialScale, value: Float) {
    val shown = animateFloatAsState(Display.dialValue(value, scale.max), tween(220), label = "dialNeedle")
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
            drawPath(needle, Face, style = Stroke(w * 0.016f))
            drawPath(needle, NeedleBlack)
        }
        drawCircle(Color(0xFF0E0D0C), radius = w * 0.062f)
        drawCircle(Chrome, radius = w * 0.036f)
    }
}

/** A dial that says [description] to a screen reader, dimmed by [visibility] where the figures are old. */
@Composable
private fun Dial(size: Dp, description: String, visibility: State<Float>, onClick: (() -> Unit)? = null, content: @Composable BoxScope.() -> Unit) {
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

/** The speed's dial in a place [room] wide, with the cruise control's set speed and the road's limit in the corners under it. */
@Composable
fun RetroSpeed(readings: Readings, size: Dp, room: Dp, fresh: Boolean) {
    val spare = ((room - size) / 2).coerceIn(0.dp, SignSpare)
    val sign = size * SIGN_SIZE + spare * SIGN_SPARE_SHARE
    Box(Modifier.size(size + spare * 2, size), contentAlignment = Alignment.Center) {
        if (readings.shows(TelemetryWidget.SPEED)) SpeedFace(readings, size, fresh)
        readings.cruise?.takeIf { readings.showsCruise }?.let { CruiseBadge(it, sign, Modifier.align(Alignment.BottomStart), fresh) }
        // The dial itself only marks it.
        readings.limit?.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }?.let { LimitSign(it, sign, Modifier.align(Alignment.BottomEnd), gaugeVisibility(fresh)) }
    }
}

/** The speed the cruise control holds, on a small round face. */
@Composable
private fun CruiseBadge(speed: Int, size: Dp, modifier: Modifier, fresh: Boolean) {
    val visibility = gaugeVisibility(fresh)
    val description = stringResource(LocalUnits.current.cruiseDescription, speed.toString())
    Box(modifier.size(size).background(Chrome, CircleShape).padding(size * 0.06f).background(Face, CircleShape).clearAndSetSemantics { contentDescription = description }, contentAlignment = Alignment.Center) {
        Column(Modifier.graphicsLayer { alpha = visibility.value }, horizontalAlignment = Alignment.CenterHorizontally) {
            CruiseGlyph(CruiseGreen, size * 0.34f)
            Text(speed.toString(), style = dialText(size * 0.34f, FontWeight.Bold), color = CruiseGreen, maxLines = 1, softWrap = false)
        }
    }
}

/** The speed on a needle, the road's limit marked on the scale with what is over it in red, a lamp lit then too, and the odometer. */
@Composable
private fun SpeedFace(readings: Readings, size: Dp, fresh: Boolean) {
    val visibility = gaugeVisibility(fresh)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    val face = speedFace(units.speedDialMax)
    Dial(size, speedDescription(readings), visibility) {
        DialFace(
            face, size,
            mark = limit?.let { Display.dialValue(it.toFloat(), face.max) },
            over = readings.speed?.takeIf { readings.overLimit }?.let { Display.dialValue(it.toFloat(), face.max) },
        ) { it.toString() }
        At(0.62f, size) { Text(stringResource(units.speedWord), style = dialText(size * 0.052f), color = InkQuiet, maxLines = 1, softWrap = false) }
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
                            Text(digit.toString(), style = dialText(size * 0.058f, FontWeight.SemiBold), color = OdometerDigit)
                        }
                    }
                }
            }
        }
        Needle(face, (readings.speed ?: 0).toFloat())
    }
}

/** The engine's speed in hundreds, with where it runs best and too fast, and the gear in a window under the hub. */
@Composable
fun RetroEngine(readings: Readings, size: Dp, fresh: Boolean) {
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val gear = readings.shows(TelemetryWidget.GEAR)
    if (!engine && !gear) return
    val visibility = gaugeVisibility(fresh)
    val description = if (engine) engineDescription(readings) else stringResource(R.string.map_gear_description, readings.gear)
    Dial(size, description, visibility) {
        if (engine) {
            DialFace(RpmFace, size, bands = listOf(RpmBest to BestGreen, RpmTooFast to SignRed)) { (it / 100).toString() }
            At(0.62f, size) { Text(stringResource(R.string.rpm_scale_hundreds), style = dialText(size * 0.052f), color = InkQuiet, maxLines = 1, softWrap = false) }
            Needle(RpmFace, (readings.rpm ?: 0).toFloat())
        } else {
            Canvas(Modifier.fillMaxSize()) { rim() }
        }
        if (gear) {
            At(0.76f, size) {
                Box(Modifier.background(Ink, RoundedCornerShape(size * 0.025f)).padding(horizontal = size * 0.045f, vertical = size * 0.008f)) {
                    Text(readings.gear, style = dialText(size * 0.11f, FontWeight.Bold), color = Face, maxLines = 1, softWrap = false)
                }
            }
        }
    }
}

/** A small dial with its needle: red on its scale is where the game warns, and the picture turns red while it does. */
@Composable
internal fun RetroInstrument(instrument: Instrument, words: InstrumentWords, size: Dp, electric: Boolean, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = gaugeVisibility(fresh)
    val shown = animateFloatAsState(instrument.share ?: 0f, tween(220), label = "smallNeedle")
    Dial(size, words.description, visibility, onClick) {
        Canvas(Modifier.fillMaxSize()) {
            rim()
            val scale = SmallFace
            val whole = scale.max.toFloat()
            faceArc(Track, scale, 0f..whole, share = 0.36f, width = 0.045f)
            instrument.low?.let { faceArc(SignRed, scale, 0f..it * whole, share = 0.36f, width = 0.045f) }
            instrument.high?.let { faceArc(SignRed, scale, it * whole..whole, share = 0.36f, width = 0.045f) }
            for (value in 0..scale.max step scale.minorStep) {
                val degrees = scale.degrees(value.toFloat())
                drawLine(Ink, point(degrees, 0.4f), point(degrees, 0.32f), strokeWidth = this.size.width * 0.018f)
            }
            if (instrument.share != null) {
                val degrees = scale.degrees(shown.value * whole)
                drawLine(Face, center, point(degrees, 0.355f), strokeWidth = this.size.width * 0.06f)
                drawLine(NeedleBlack, center, point(degrees, 0.34f), strokeWidth = this.size.width * 0.03f)
            }
            drawCircle(Chrome, radius = this.size.width * 0.05f)
        }
        val ink = if (instrument.alert) AlertInk else Ink
        At(0.655f, size) { InstrumentGlyph(instrument.kind, electric, ink, size * 0.16f) }
        At(0.81f, size) {
            Row(horizontalArrangement = Arrangement.spacedBy(size * 0.025f)) {
                Text(words.figure, Modifier.alignByBaseline(), style = dialText(size * 0.15f, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
                // What is longer than a unit, how far the fuel goes, is in the details.
                val unit = size * 0.095f
                if (instrument.kind.widget !in Tanks && words.unit != null && unit >= SmallestWords) Text(words.unit, Modifier.alignByBaseline(), style = dialText(unit), color = InkQuiet, maxLines = 1, softWrap = false)
            }
        }
    }
}

internal val Tanks = setOf(TelemetryWidget.FUEL, TelemetryWidget.ADBLUE)

private val FigureWindow = RoundedCornerShape(4.dp)

/** A figure of the trip on a plate like the dials' faces, in a black window as the odometer's. */
@Composable
internal fun RetroFigure(figure: String?, words: String?, description: String, alert: Boolean, fresh: Boolean, onClick: (() -> Unit)?, glyph: @Composable (Color, Dp) -> Unit) {
    val visibility = gaugeVisibility(fresh)
    val ink = if (alert) AlertInk else Ink
    Row(
        Modifier.background(Chrome, CabShapes.inner).padding(2.dp).clip(CabShapes.inner).background(Brush.verticalGradient(listOf(Face, FaceEdge)))
            .pressable(onClick).describedButton(description, onClick).heightIn(min = 30.dp).padding(horizontal = 6.dp, vertical = 3.dp).graphicsLayer { alpha = visibility.value },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        glyph(ink, 20.dp)
        if (figure != null) {
            Text(
                figure,
                Modifier.background(NeedleBlack, FigureWindow).padding(horizontal = 5.dp, vertical = 1.dp),
                style = TabularNumbers.copy(fontSize = 16.sp, lineHeight = 20.sp, fontWeight = FontWeight.Bold),
                color = if (alert) LampLit else OdometerDigit,
                maxLines = 1,
                softWrap = false,
            )
        }
        if (words != null) Text(words, style = CabType.caption, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
