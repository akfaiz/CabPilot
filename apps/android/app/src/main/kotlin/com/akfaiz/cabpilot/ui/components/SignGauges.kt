package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab

/*
 * The road signs dashboard: the speed and the engine on white plates with a black line, each over a scale that is a piece of
 * road. Everything is a share of the plate, whichever of its sides leaves less room; only the scales are as wide as it is.
 */

/** The line within the edge of a sign: how far in it is, and how wide. */
internal val SignLineInset = 4.dp
internal val SignLineWidth = 2.dp
internal val SignCorner = 14.dp

internal val SignBlack = Color(0xFF15181A)
private val SignGreen = Color(0xFF0B7A43)
private val BestBand = Color(0xFF8FCFA9)
private val Asphalt = Color(0xFF33383B)

/** The sizes the plates are drawn for; one of another shape has what stands on it in the middle. */
private const val PLATE_WIDTH = 456f
private const val ENGINE_HEIGHT = 142f

/** How much of the height of its plate the speed with all that is under it takes, and the gear with the scale beside it. */
private const val SPEED_PARTS = 326f
private const val ENGINE_PARTS = 110f

/** What stands on a plate keeps this far off its edge, and so off the line, however small it is. */
private val PlateMargin = 12.dp

/** Nothing is drawn on a plate that is only a sliver, as in a window split too narrow. */
private val PlateLeast = 24.dp

/** The face of a sign: its [ground] and, a little within the edge, a [line] around it. */
internal fun Modifier.sign(ground: Color, line: Color, corner: Dp = SignCorner): Modifier =
    clip(RoundedCornerShape(corner)).background(ground).drawBehind {
        val width = SignLineWidth.toPx()
        val within = SignLineInset.toPx() + width / 2
        if (size.minDimension > within * 2) inset(within) {
            drawRoundRect(line, cornerRadius = CornerRadius((corner.toPx() - within).coerceAtLeast(0f)), style = Stroke(width))
        }
    }

/** Words of a sign, [size]d with it and smaller where they would not fit in [room]: never cut. */
@Composable
internal fun SignText(words: String, size: Dp, room: Dp, color: Color, modifier: Modifier = Modifier, tight: Boolean = false, weight: FontWeight = FontWeight.Bold) {
    fun TextStyle.spaced() = if (tight) copy(letterSpacing = (-0.04).em) else this
    val wide = textWidth(words, dialText(size, weight).spaced())
    val fitting = if (wide > room && wide > 0.dp) size * (room.coerceAtLeast(0.dp) / wide) * 0.98f else size
    Text(words, modifier, style = dialText(fitting, weight).spaced(), color = color, maxLines = 1, softWrap = false)
}

/**
 * The speed as large as the plate allows, red over the road's limit, with the limit's sign beside it and under it the unit, the
 * odometer and the cruise control's set speed. The scale is a road, driven as far as the speed, with a red mark at the limit.
 * Without the speed the sign stands alone.
 */
@Composable
internal fun SignSpeed(readings: Readings, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val units = LocalUnits.current
    val ink = Cab.colors.ink
    BoxWithConstraints(Modifier.fillMaxSize().sign(Cab.colors.card, ink), contentAlignment = Alignment.Center) {
        if (minOf(maxWidth, maxHeight) < PlateLeast) return@BoxWithConstraints
        if (!readings.shows(TelemetryWidget.SPEED)) {
            if (limit != null) LimitSign(limit, minOf(maxWidth, maxHeight) * 0.7f, Modifier, visibility, elevation = 0.dp)
            return@BoxWithConstraints
        }
        val unit = minOf(maxWidth / PLATE_WIDTH, (maxHeight - PlateMargin * 1.2f) / SPEED_PARTS)
        val room = maxWidth - maxOf(unit * 24, PlateMargin) * 2
        val signSize = unit * 130
        val speed = speedDescription(readings)
        Box(Modifier.width(room).height(unit * SPEED_PARTS)) {
            Row(Modifier.fillMaxWidth().offset(y = unit * 10).height(unit * 168), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                SignText(
                    speedWords(readings), unit * 206, if (limit == null) room else room - signSize - unit * 12, if (readings.overLimit) Cab.colors.danger else ink,
                    Modifier.wrapContentHeight(unbounded = true).clearAndSetSemantics { contentDescription = speed }.graphicsLayer { alpha = visibility.value },
                    tight = true,
                )
                if (limit != null) LimitSign(limit, signSize, Modifier.align(Alignment.Top), visibility, elevation = 0.dp)
            }
            Row(Modifier.fillMaxWidth().offset(y = unit * 188).height(unit * 42).graphicsLayer { alpha = visibility.value }, verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(units.speedWord), Modifier.clearAndSetSemantics {}, style = dialText((unit * 29).coerceAtLeast(SmallestWords)), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
                Box(Modifier.weight(1f).padding(horizontal = unit * 20)) {
                    readings.odometer?.let { Odometer(it, (unit * 22).coerceAtLeast(SmallestWords), visibility) }
                }
                readings.cruise?.takeIf { readings.showsCruise }?.let { cruise ->
                    val set = stringResource(units.cruiseDescription, cruise.toString())
                    Row(Modifier.clearAndSetSemantics { contentDescription = set }, Arrangement.spacedBy(unit * 8), Alignment.CenterVertically) {
                        CruiseGlyph(SignGreen, unit * 40)
                        Text(cruise.toString(), style = dialText(unit * 40, FontWeight.Bold), color = SignGreen, maxLines = 1, softWrap = false)
                    }
                }
            }
            RoadScale(readings.speed ?: 0, limit, units.speedDialMax, unit, visibility, Modifier.offset(y = unit * 242))
        }
    }
}

/** The road from 0 to [max]: gray ahead, asphalt with its white line as far as the [speed], a red mark at the [limit], and the numbers under it. */
@Composable
private fun RoadScale(speed: Int, limit: Int?, max: Int, unit: Dp, visibility: State<Float>, modifier: Modifier) {
    val driven = animateFloatAsState(Display.dialValue(speed.toFloat(), max) / max, tween(220), label = "road")
    val ahead = Cab.colors.line
    Column(modifier.fillMaxWidth().graphicsLayer { alpha = visibility.value }) {
        Spacer(
            Modifier.fillMaxWidth().height(unit * 46).drawBehind {
                val u = unit.toPx()
                val road = Offset(0f, 6 * u)
                val high = 34 * u
                val corner = CornerRadius(4 * u)
                val reached = size.width * driven.value.coerceIn(0f, 1f)
                drawRoundRect(ahead, road, Size(size.width, high), corner)
                if (reached > 0f) clipRect(right = reached) {
                    drawRoundRect(Asphalt, road, Size(size.width, high), corner)
                    var x = 10 * u
                    while (x < reached) {
                        drawRect(Color.White, Offset(x, road.y + high / 2 - 2 * u), Size(16 * u, 4 * u))
                        x += 35 * u
                    }
                }
                if (limit != null) {
                    val wide = 6 * u
                    val at = size.width * Display.dialValue(limit.toFloat(), max) / max
                    drawRect(SignRed, Offset((at - wide / 2).coerceIn(0f, size.width - wide), 0f), Size(wide, size.height))
                }
            },
        )
        // On a small plate they are larger than their share, into the room under them.
        ScaleNumbers(0..max step 20, max, maxOf(unit * 20, minOf(SmallestFigure, unit * 34)))
    }
}

/** The numbers under a scale, each in the middle of its place but for the first and the last, which end where the scale does. One that would touch the last is left out, and all where they would be too small to read. */
@Composable
private fun ScaleNumbers(values: IntProgression, max: Int, size: Dp) {
    if (size < SmallestWords) return
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(size, FontWeight.Bold)
    val ink = Cab.colors.ink
    Spacer(
        Modifier.fillMaxWidth().height(size * 1.2f).drawWithCache {
            val numbers = values.map { value ->
                val text = measurer.measure(value.toString(), style, maxLines = 1)
                val last = (this.size.width - text.size.width).coerceAtLeast(0f)
                text to Offset((this.size.width * value / max - text.size.width / 2f).coerceIn(0f, last), 0f)
            }
            val last = numbers.last()
            val apart = numbers.filter { (text, at) -> at.x + text.size.width * 1.2f < last.second.x } + last
            onDrawBehind { for ((text, at) in apart) drawText(text, color = ink, topLeft = at) }
        },
    )
}

/** The gear on a green sign, and beside it the engine's speed over its scale: pale green where it runs best, and the red arrows of a sharp bend where it is too fast. */
@Composable
internal fun SignEngine(readings: Readings, fresh: Boolean) {
    val visibility = freshVisibility(fresh)
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val gear = readings.shows(TelemetryWidget.GEAR)
    BoxWithConstraints(Modifier.fillMaxSize().sign(Cab.colors.card, Cab.colors.ink), contentAlignment = Alignment.Center) {
        if (minOf(maxWidth, maxHeight) < PlateLeast) return@BoxWithConstraints
        val unit = minOf(maxWidth / PLATE_WIDTH, maxHeight / ENGINE_HEIGHT, (maxHeight - PlateMargin * 1.6f) / ENGINE_PARTS)
        Row(Modifier.fillMaxWidth().padding(horizontal = maxOf(unit * 16, PlateMargin * 0.8f)).height(unit * ENGINE_PARTS), Arrangement.spacedBy(unit * 20), Alignment.CenterVertically) {
            if (gear) {
                val description = stringResource(R.string.map_gear_description, readings.gear)
                Box(
                    (if (engine) Modifier.width(unit * 132) else Modifier.weight(1f)).fillMaxHeight().background(SignGreen, RoundedCornerShape(unit * 8)).clearAndSetSemantics { contentDescription = description },
                    contentAlignment = Alignment.Center,
                ) { SignText(readings.gear, unit * 58, unit * 116, Color.White, Modifier.graphicsLayer { alpha = visibility.value }) }
            }
            if (engine) {
                val description = engineDescription(readings)
                val fast = (readings.rpm ?: 0) >= RpmTooFast.start
                Column(Modifier.weight(1f).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }) {
                    Row(Modifier.height(unit * 50), Arrangement.spacedBy(unit * 10)) {
                        Text(rpmWords(readings), Modifier.alignByBaseline(), style = dialText(unit * 42, FontWeight.Bold), color = if (fast) Cab.colors.danger else Cab.colors.ink, maxLines = 1, softWrap = false)
                        Text(stringResource(R.string.unit_rpm), Modifier.alignByBaseline(), style = dialText((unit * 23).coerceAtLeast(SmallestWords)), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
                    }
                    RpmScale(readings.rpm ?: 0, unit)
                    // In hundreds, as on a truck's own.
                    ScaleNumbers(0..RPM_MAX / 100 step 10, RPM_MAX / 100, unit * 19)
                }
            }
        }
    }
}

@Composable
private fun RpmScale(rpm: Int, unit: Dp) {
    val reach = animateFloatAsState(Display.dialValue(rpm.toFloat(), RPM_MAX) / RPM_MAX, tween(220), label = "rpmScale")
    val track = Cab.colors.line
    Spacer(
        Modifier.fillMaxWidth().height(unit * 34).drawBehind {
            val u = unit.toPx()
            val top = 6 * u
            val high = 22 * u
            fun x(value: Float) = size.width * value / RPM_MAX
            val at = size.width * reach.value.coerceIn(0f, 1f)
            drawRect(track, Offset(0f, top), Size(size.width, high))
            drawRect(BestBand, Offset(x(RpmBest.start), top), Size(x(RpmBest.endInclusive - RpmBest.start), high))
            drawRect(Color.White, Offset(x(RpmTooFast.start), top), Size(size.width - x(RpmTooFast.start), high))
            drawRect(Asphalt, Offset(0f, top), Size(at, high))
            // Over what is run, too: they are what must be seen then.
            bendArrows(x(RpmTooFast.start), top, high)
            val wide = 5 * u
            drawRect(SignBlack, Offset((at - wide / 2).coerceIn(0f, size.width - wide), 0f), Size(wide, size.height))
        },
    )
}

/** Red arrows to the right from [from] to the end of the scale. */
private fun DrawScope.bendArrows(from: Float, top: Float, high: Float) {
    val step = high * 0.72f
    val thick = high * 0.42f
    clipRect(from, top, size.width, top + high) {
        var x = from
        while (x < size.width) {
            val arrow = Path().apply {
                moveTo(x, top)
                lineTo(x + thick, top)
                lineTo(x + thick + high * 0.34f, top + high / 2)
                lineTo(x + thick, top + high)
                lineTo(x, top + high)
                lineTo(x + high * 0.34f, top + high / 2)
                close()
            }
            drawPath(arrow, SignRed)
            x += step
        }
    }
}
