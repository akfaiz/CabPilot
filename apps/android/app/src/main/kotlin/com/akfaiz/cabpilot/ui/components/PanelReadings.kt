package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.theme.StatusColors

/*
 * The readings together on one card, for the panel layout: the engine's speed as a row of bars over the speed, the gear and
 * the fuel side by side. The sizes here are those at the usual size; everything on the card is scaled together.
 */

private val SpeedWidth = 150.dp

/** The limit's sign beside the speed, and where the speed is hidden. */
private val SignBeside = 38.dp
private val SignAlone = 56.dp

private val TileWidth = 68.dp
private val TankWidth = 82.dp

/** The engine's speed in figures, with its unit. */
private val RpmWidth = 78.dp

/** The bars are too thin to tell apart on a narrower card. */
private val WidthWithBars = 244.dp

private val PartGap = 12.dp
private val SidePadding = 16.dp
private val EndPadding = 12.dp
private val BodyHeight = 86.dp
private val BarsHeight = 22.dp
private val BarsGap = 11.dp

private const val RPM_MAX = 3000
private const val RPM_BAR = 100
private const val TANK_PARTS = 8

/** The part of a bar's place that is the bar itself; the rest is the room to the next. */
private const val BAR_SHARE = 0.76f

/**
 * One card with all the readings, [width] by [height] at its usual size, fitted to the room as [GaugeCluster] says. [content] is
 * told how much larger than usual it is to be, and how far what stands on the card is dimmed.
 */
@Composable
internal fun FittedReadings(width: Dp, height: Dp, share: Float, fresh: Boolean, modifier: Modifier, content: @Composable (Float, State<Float>) -> Unit) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) {
        val scale = minOf(LocalDensity.current.fontScale.coerceIn(1f, LARGEST) * share, maxWidth / width, maxHeight * HEIGHT_SHARE / height).coerceAtLeast(SMALLEST)
        content(scale, animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "cardFresh"))
    }
}

/** The readings on their card, without those the driver hid, and no card at all where none is left. */
@Composable
internal fun PanelReadings(readings: Readings, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier, dials: Modifier, share: Float) {
    val speed = readings.shows(TelemetryWidget.SPEED)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    val engine = readings.shows(TelemetryWidget.ENGINE)
    val fuel = readings.shows(TelemetryWidget.FUEL)
    // The set speed keeps its place while there is none, so the fuel does not move whenever the cruise control is used.
    val tile = readings.shows(TelemetryWidget.GEAR) || speed && readings.shows(TelemetryWidget.CRUISE)
    val parts = listOfNotNull(if (speed) SpeedWidth else SignAlone.takeIf { limit != null }, TileWidth.takeIf { tile }, TankWidth.takeIf { fuel })
    if (parts.isEmpty() && !engine) return
    val partsWidth = parts.fold(0.dp) { sum, part -> sum + part } + PartGap * maxOf(0, parts.size - 1)
    val inner = if (engine) maxOf(partsWidth, WidthWithBars) else partsWidth
    val height = EndPadding * 2 + (if (engine) BarsHeight else 0.dp) + (if (parts.isNotEmpty()) BodyHeight else 0.dp) + (if (engine && parts.isNotEmpty()) BarsGap else 0.dp)
    FittedReadings(inner + SidePadding * 2, height, share, fresh, modifier) { scale, visibility ->
        Panel(dials, elevation = OverlayElevation) {
            Column(
                Modifier.padding(horizontal = SidePadding * scale, vertical = EndPadding * scale).width(inner * scale),
                verticalArrangement = Arrangement.spacedBy(BarsGap * scale),
            ) {
                if (engine) EngineBars(readings, scale, visibility)
                if (parts.isNotEmpty()) Row(Modifier.fillMaxWidth().height(BodyHeight * scale), horizontalArrangement = Arrangement.spacedBy(PartGap * scale), verticalAlignment = Alignment.CenterVertically) {
                    // The engine's bars can be wider than the rest: the first that can use the room takes it.
                    if (speed) SpeedPart(readings, limit, scale, visibility, Modifier.weight(1f))
                    else if (limit != null) LimitSign(limit, SignAlone * scale, Modifier, visibility, elevation = 0.dp)
                    if (tile) GearTile(readings, scale, visibility, if (!speed && !fuel) Modifier.weight(1f) else Modifier.width(TileWidth * scale))
                    if (fuel) TankPart(readings, scale, visibility, onFuel, if (speed) Modifier.width(TankWidth * scale) else Modifier.weight(1f))
                }
            }
        }
    }
}

/** The engine's speed as bars that light up with it, green where it runs best and red where too fast, with lines under them that mark both. */
@Composable
private fun EngineBars(readings: Readings, scale: Float, visibility: State<Float>) {
    val description = engineDescription(readings)
    val reach = animateFloatAsState(Display.dialValue((readings.rpm ?: 0).toFloat(), RPM_MAX), tween(220), label = "engineBars")
    val off = Cab.colors.line
    val lit = Cab.colors.accent
    val red = RingRed
    Row(
        Modifier.fillMaxWidth().height(BarsHeight * scale).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
        horizontalArrangement = Arrangement.spacedBy(PartGap * scale),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Canvas(Modifier.weight(1f).fillMaxHeight()) {
            val place = size.width * RPM_BAR / RPM_MAX
            for (value in 0 until RPM_MAX step RPM_BAR) {
                val color = when {
                    value >= reach.value -> off
                    value >= RpmTooFast.start -> red
                    value >= RpmBest.start && value < RpmBest.endInclusive -> BestGreen
                    else -> lit
                }
                drawRect(color, Offset(place * value / RPM_BAR, 0f), Size(place * BAR_SHARE, size.height * 0.68f))
            }
            for ((range, color) in listOf(RpmBest to BestGreen, RpmTooFast to red)) {
                val from = size.width * range.start / RPM_MAX
                val to = size.width * range.endInclusive / RPM_MAX - place * (1 - BAR_SHARE)
                drawRect(color, Offset(from, size.height * 0.82f), Size(to - from, size.height * 0.14f))
            }
        }
        Row(Modifier.width(RpmWidth * scale), horizontalArrangement = Arrangement.spacedBy(3.dp * scale, Alignment.End)) {
            Text(rpmWords(readings), Modifier.alignByBaseline(), style = dialText(16.dp * scale, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
            Text(stringResource(R.string.unit_rpm), Modifier.alignByBaseline(), style = dialText(11.dp * scale), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
        }
    }
}

/** The speed with the road's [limit] beside it, over a bar on which the limit is a red mark and what lies past it red. */
@Composable
private fun SpeedPart(readings: Readings, limit: Int?, scale: Float, visibility: State<Float>, modifier: Modifier) {
    val description = speedDescription(readings)
    val shown = speedWords(readings)
    val max = LocalUnits.current.speedDialMax
    val reach = animateFloatAsState(Display.dialValue((readings.speed ?: 0).toFloat(), max), tween(220), label = "speedBar")
    val track = Cab.colors.line
    val fill = Cab.colors.accent
    val red = RingRed
    val redTrack = red.copy(alpha = if (LocalDarkTheme.current) 0.32f else 0.18f)
    Column(modifier.fillMaxHeight(), verticalArrangement = Arrangement.SpaceBetween) {
        Row(Modifier.height(64.dp * scale), horizontalArrangement = Arrangement.spacedBy(6.dp * scale), verticalAlignment = Alignment.CenterVertically) {
            Text(
                shown,
                // The line is taller than the figure and the row; three digits need the width that two leave over.
                Modifier.wrapContentHeight(unbounded = true).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
                style = dialText((if (shown.length > 2) 52.dp else 72.dp) * scale, FontWeight.Bold).copy(letterSpacing = (-0.045).em),
                color = if (readings.overLimit) StatusColors.problem else Cab.colors.ink,
                maxLines = 1,
                softWrap = false,
            )
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp * scale)) {
                if (limit != null) LimitSign(limit, SignBeside * scale, Modifier, visibility, elevation = 0.dp)
                Text(
                    stringResource(LocalUnits.current.speedWord),
                    Modifier.clearAndSetSemantics {}.graphicsLayer { alpha = visibility.value },
                    style = dialText(11.5.dp * scale), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false,
                )
            }
        }
        Canvas(Modifier.fillMaxWidth().height(14.dp * scale).graphicsLayer { alpha = visibility.value }) {
            val allowed = limit?.coerceAtMost(max)?.toFloat() ?: max.toFloat()
            fun stretch(color: Color, from: Float, to: Float) {
                if (to > from) drawRect(color, Offset(size.width * from / max, size.height * 0.36f), Size(size.width * (to - from) / max, size.height * 0.43f))
            }
            stretch(track, 0f, allowed)
            stretch(redTrack, allowed, max.toFloat())
            stretch(fill, 0f, minOf(reach.value, allowed))
            stretch(red, allowed, reach.value)
            if (limit != null && limit <= max) {
                val line = 3.dp.toPx() * scale
                drawRect(red, Offset((size.width * allowed / max - line / 2).coerceAtMost(size.width - line), size.height * 0.08f), Size(line, size.height * 0.92f))
            }
        }
    }
}

/** The gear, and the speed the cruise control holds under it. With the gear hidden that has the tile to itself, and is a dash while there is none. */
@Composable
private fun GearTile(readings: Readings, scale: Float, visibility: State<Float>, modifier: Modifier) {
    val gear = readings.shows(TelemetryWidget.GEAR)
    val cruise = readings.cruise.takeIf { readings.showsCruise }
    val gearDescription = stringResource(R.string.map_gear_description, readings.gear)
    val cruiseDescription = cruise?.let { stringResource(LocalUnits.current.cruiseDescription, it.toString()) }
    // The gear is read out with the engine, as in the other layouts.
    val description = listOfNotNull(gearDescription.takeIf { gear && !readings.shows(TelemetryWidget.ENGINE) }, cruiseDescription).joinToString()
    val spoken = Modifier.clearAndSetSemantics { if (description.isNotEmpty()) contentDescription = description }
    Column(
        modifier.fillMaxHeight().then(spoken).clip(CabShapes.button).background(Cab.colors.soft).graphicsLayer { alpha = visibility.value },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(5.dp * scale, Alignment.CenterVertically),
    ) {
        if (gear) {
            Text(readings.gear, style = dialText(28.dp * scale, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
            if (cruise == null) {
                Text(stringResource(R.string.widget_gear), style = dialText(12.dp * scale), color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
            } else {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp * scale)) {
                    CruiseGlyph(Cab.colors.accent, 17.dp * scale)
                    Text(cruise.toString(), style = dialText(15.dp * scale, FontWeight.Bold), color = Cab.colors.accent, maxLines = 1, softWrap = false)
                }
            }
        } else {
            val ink = if (cruise == null) Cab.colors.inkQuiet else Cab.colors.accent
            CruiseGlyph(ink, 26.dp * scale)
            Text(cruise?.toString() ?: "–", style = dialText(24.dp * scale, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
        }
    }
}

/** What is in the tank, over a bar in parts of how full that is and how far it goes. No bar from a PC that does not send how much the tank holds. */
@Composable
private fun TankPart(readings: Readings, scale: Float, visibility: State<Float>, onClick: () -> Unit, modifier: Modifier) {
    val percent = readings.fuelPercent
    val ink = if (readings.fuelAlert) StatusColors.problem else Cab.colors.ink
    val lit = if (readings.fuelAlert) StatusColors.problem else Cab.colors.accent
    val off = Cab.colors.line
    val words: Dp = if (percent == null) 15.dp else 20.dp
    Box(modifier.fillMaxHeight().clip(CabShapes.inner).describedButton(fuelDescription(readings), onClick).pressable(onClick), contentAlignment = Alignment.CenterStart) {
        Column(Modifier.fillMaxWidth().graphicsLayer { alpha = visibility.value }, verticalArrangement = Arrangement.spacedBy(7.dp * scale)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp * scale)) {
                EnergyGlyph(readings.electric, ink, 20.dp * scale)
                // Litres and kWh are a longer word than a share.
                Text(fuelWords(readings), style = dialText(words * scale, FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
            }
            if (percent != null) Canvas(Modifier.fillMaxWidth().height(9.dp * scale)) {
                // Never without a part: an empty bar would look like one with nothing to say.
                val full = Display.tankParts(percent, TANK_PARTS)
                val gap = 2.dp.toPx() * scale
                val part = (size.width - gap * (TANK_PARTS - 1)) / TANK_PARTS
                for (index in 0 until TANK_PARTS) drawRect(if (index < full) lit else off, Offset((part + gap) * index, 0f), Size(part, size.height))
            }
            readings.fuelRange?.let { range ->
                Text(stringResource(LocalUnits.current.longDistance, "%,d".format(range)), style = dialText(14.dp * scale, FontWeight.SemiBold), color = ink, maxLines = 1, softWrap = false)
            }
        }
    }
}
