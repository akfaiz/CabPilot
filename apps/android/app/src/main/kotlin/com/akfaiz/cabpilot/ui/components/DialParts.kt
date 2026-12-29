package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.CacheDrawScope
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/*
 * What dials and rings are drawn with: the scale, the words on it, and the parts of a black instrument with a needle, which the
 * classic layout and the retro dashboard share.
 */

/** A dial's scale: from 0 at [start] degrees (clockwise from three o'clock) over [sweep] degrees to [max]. */
internal class DialScale(val max: Int, val step: Int, val minorStep: Int, val start: Float, val sweep: Float) {
    fun degrees(value: Float) = start + sweep * value / max
}

/** Puts words on a dial with their middle at [x] and [y], shares of the dial's size. */
@Composable
internal fun BoxScope.At(y: Float, dial: Dp, x: Float = 0.5f, content: @Composable () -> Unit) {
    Box(Modifier.align(Alignment.Center).offset(dial * (x - 0.5f), dial * (y - 0.5f))) { content() }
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

/** Smaller than this the words on a gauge cannot be read. */
internal val SmallestWords = 8.dp

/** The same for a figure that is read while driving, as how much there is in the tank. */
internal val SmallestFigure = 10.dp

/** The road's limit on the scale: seen on the blue, and on the red past it. */
internal val LimitYellow = Color(0xFFF2C230)

internal val DialBlack = Color(0xFF1B1C1E)
internal val DialBlackEdge = Color(0xFF0B0B0C)
internal val DialInk = Color(0xFFF4F5F5)
internal val DialInkQuiet = Color(0xFFB4B7BA)

/** The needles end short of the scale, so they are told from what is red on it. */
internal val NeedleRed = Color(0xFFF5372D)
private val HubLight = Color(0xFF47494C)

/** Words and pictures of what the game warns of. */
internal val AlertInk = Color(0xFFFF6459)
/** What is on beside an instrument, as the cruise control. */
internal val CruiseGreen = Color(0xFF3BE07C)

/** Light from the top left on polished metal, which mirrors the dark of the cab too. */
internal val Chrome = Brush.linearGradient(
    0f to Color(0xFFFFFFFF), 0.3f to Color(0xFFB4B8BB), 0.5f to Color(0xFF5B5F63), 0.62f to Color(0xFFE4E7E9), 0.8f to Color(0xFF8A8E92), 1f to Color(0xFFDDE0E2),
)
internal val ChromeRing = Brush.sweepGradient(
    0f to Color(0xFF8E9296), 0.08f to Color(0xFFE9ECEE), 0.2f to Color(0xFF54585C), 0.36f to Color(0xFFA9ADB0), 0.5f to Color(0xFF6A6E72),
    0.62f to Color(0xFFFFFFFF), 0.72f to Color(0xFFC4C8CB), 0.86f to Color(0xFF4A4E52), 1f to Color(0xFF8E9296),
)

/** A place on a dial: at so many [degrees], a [share] of its size from its center. */
internal fun DrawScope.onDial(degrees: Float, share: Float): Offset {
    val angle = Math.toRadians(degrees.toDouble())
    return center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (size.width * share)
}

/** The numbers of a dial with where each is drawn, their outer edges [radius] from its center, a share of its size. */
internal fun CacheDrawScope.dialLabels(measurer: TextMeasurer, scale: DialScale, style: TextStyle, radius: Float, words: (Int) -> String): List<Pair<TextLayoutResult, Offset>> {
    val center = Offset(size.width / 2, size.height / 2)
    return (0..scale.max step scale.step).map { value ->
        val text = measurer.measure(words(value), style, maxLines = 1)
        // A wide number stands further in than a narrow one, so all of them keep the same distance to their ticks.
        val angle = Math.toRadians(scale.degrees(value.toFloat()).toDouble())
        val half = Offset(text.size.width / 2f, text.size.height / 2f)
        val reach = (abs(cos(angle)) * half.x + abs(sin(angle)) * half.y * 0.7).toFloat()
        text to center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (size.width * radius - reach) - half
    }
}

/** The black cap the needle turns on, lit from above. */
internal fun DrawScope.hub(radius: Float) {
    drawCircle(Color(0xFF050506), radius * 1.06f)
    drawCircle(Brush.linearGradient(listOf(HubLight, Color(0xFF111213)), center - Offset(radius, radius), center + Offset(radius, radius) * 0.6f), radius)
}

/**
 * A needle, all in shares of the dial's size: half its width at the [root] and at the [tip], where it ends from the left of the
 * dial, how wide the [edge] around it in the color of the face is, and the radius of the [hub].
 */
internal class NeedleShape(val root: Float, val tip: Float, val end: Float, val hub: Float, val edge: Float = 0f)

/** The needle: it glides to each new reading, and rests on the last mark when the reading is past it. */
@Composable
internal fun Needle(scale: DialScale, value: Float, shape: NeedleShape) {
    val shown = animateFloatAsState(Display.dialValue(value, scale.max), tween(220), label = "dialNeedle")
    Spacer(
        Modifier.fillMaxSize().drawWithCache {
            val w = size.width
            // Only turned from frame to frame: the shape is made once for each size.
            val needle = Path().apply {
                moveTo(w * 0.5f, w * (0.5f - shape.root))
                lineTo(w * shape.end, w * (0.5f - shape.tip))
                lineTo(w * shape.end, w * (0.5f + shape.tip))
                lineTo(w * 0.5f, w * (0.5f + shape.root))
                close()
            }
            val edge = if (shape.edge > 0f) Stroke(w * shape.edge) else null
            onDrawBehind {
                rotate(scale.degrees(shown.value)) {
                    if (edge != null) drawPath(needle, DialBlack, style = edge)
                    drawPath(needle, NeedleRed)
                }
                hub(w * shape.hub)
            }
        },
    )
}

/** The speed the cruise control holds, on a small round face. */
@Composable
internal fun CruiseBadge(speed: Int, size: Dp, modifier: Modifier, visibility: State<Float>) {
    val description = stringResource(LocalUnits.current.cruiseDescription, speed.toString())
    Box(modifier.size(size).background(Chrome, CircleShape).padding(size * 0.06f).background(DialBlack, CircleShape).clearAndSetSemantics { contentDescription = description }, contentAlignment = Alignment.Center) {
        Column(Modifier.graphicsLayer { alpha = visibility.value }, horizontalAlignment = Alignment.CenterHorizontally) {
            CruiseGlyph(CruiseGreen, size * 0.34f)
            Text(speed.toString(), style = dialText(size * 0.34f, FontWeight.Bold), color = CruiseGreen, maxLines = 1, softWrap = false)
        }
    }
}
