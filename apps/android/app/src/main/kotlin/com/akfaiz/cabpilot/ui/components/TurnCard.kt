package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.domain.Then
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.ui.theme.BlueSignColors
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.CockpitLaneColors
import com.akfaiz.cabpilot.ui.theme.CockpitWayColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import com.akfaiz.cabpilot.ui.theme.VfdWayColors
import com.akfaiz.cabpilot.ui.theme.WithColors

/**
 * The next maneuver: its arrow, how far to it and what to do there, at the side how far to the next traffic light
 * ([lightM]), and along the foot the lanes to do it from. On a [low] screen, where other things stand right under it, the
 * lanes take the place of the words, so that it grows no taller for them. With [leftOnly] they keep to the left of the
 * foot, where buttons may reach over its right.
 */
@Composable
fun TurnCard(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, lightM: Float? = null, low: Boolean = false, leftOnly: Boolean = false) {
    BoxWithConstraints(modifier.widthIn(max = 440.dp)) {
        val small = LocalSmallOverlay.current
        val lanes = turn.lanes
        // The lanes say it with the big arrow where there is no height for the words as well.
        val brief = lanes.isNotEmpty() && (low || maxHeight < 68.dp + 58.dp * LocalDensity.current.fontScale)
        val what = maneuverWords(turn.turn, turn.exit)
        val narrow = maxWidth < 260.dp
        val side = if (narrow && !small) 12.dp else 14.dp
        val gap = if (narrow && !small) 10.dp else 12.dp
        val glyph = if (small) 32.dp else 44.dp
        val distance = distanceWords(turn.distanceM)
        val distanceStyle = TabularNumbers.copy(fontSize = if (small) 22.sp else 32.sp, lineHeight = if (small) 26.sp else 36.sp, fontWeight = FontWeight.Bold)
        val light = lightM?.let { distanceWords(it) }
        val lightStyle = TabularNumbers.copy(fontSize = if (small) 13.sp else 15.sp, lineHeight = if (small) 16.sp else 20.sp, fontWeight = FontWeight.SemiBold)
        // Beside the distance only where both are whole; else under the words.
        val lightBeside = light != null && side * 2 + glyph + gap * 2 + textWidth(distance, distanceStyle) + textWidth(light, lightStyle) <= maxWidth
        // The figures are old once the PC has gone quiet: dimmed as the dials' are, never as if they were current.
        val visibility = freshVisibility(fresh)
        CardFace(
            if (small) CabShapes.button else CabShapes.card,
            Modifier.widthIn(min = if (small) 0.dp else minOf(260.dp, maxWidth)).semantics(mergeDescendants = true) {},
        ) { frame ->
            // As wide as its widest line, for the lanes to share all of it.
            Column(Modifier.width(IntrinsicSize.Max).graphicsLayer { alpha = visibility.value }) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = side - frame, vertical = (if (small) 8.dp else 10.dp) - frame).then(if (brief) Modifier.semantics { contentDescription = what } else Modifier),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(gap),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, glyph)
                    Column(Modifier.weight(1f)) {
                        // There, with no turn left to take: a distance would only contradict it.
                        if (route.arrived && turn.turn == Turn.ARRIVE) {
                            Text(stringResource(R.string.nav_arrived), style = CabType.title, maxLines = 2)
                        } else if (turn.turn.boards && turn.distanceM <= 0f) {
                            // At the terminal or aboard: there is no distance left to drive to it.
                            Text(what, style = CabType.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        } else {
                            WithThen(turn.then, small = true) {
                                // Never wrapped or cut: "13" for 130 m would be wrong, and the unit is part of the figure.
                                Figure(distance, distanceStyle)
                            }
                            // Only what to do. Where the route ends is said with the arrival, not as if it were this exit's sign.
                            if (!brief) Text(
                                what,
                                style = CabType.title.copy(
                                    fontWeight = FontWeight.Normal,
                                    fontSize = if (small) 15.sp else 17.sp,
                                    lineHeight = if (small) 20.sp else 22.sp,
                                ),
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (light != null && !lightBeside) NextLightRow(light, lightStyle)
                    }
                    if (light != null && lightBeside) NextLightColumn(light, lightStyle, if (small) 18.dp else 22.dp)
                }
                if (lanes.isNotEmpty()) LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, if (small || brief) 28.dp else 38.dp, fill = !leftOnly)
            }
        }
    }
}

/** How far it is to the next traffic light on the route. What the light shows is not known, so nothing here says it. */
@Composable
private fun NextLightColumn(distance: String, style: TextStyle, glyph: Dp) {
    val words = stringResource(R.string.nav_light_ahead, distance)
    Column(Modifier.clearAndSetSemantics { contentDescription = words }, horizontalAlignment = Alignment.CenterHorizontally) {
        TrafficLightGlyph(Cab.colors.ink, glyph)
        Figure(distance, style)
    }
}

/** The same in one line. */
@Composable
private fun NextLightRow(distance: String, style: TextStyle) {
    val words = stringResource(R.string.nav_light_ahead, distance)
    Row(
        Modifier.clearAndSetSemantics { contentDescription = words },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        TrafficLightGlyph(Cab.colors.ink, 18.dp)
        Figure(distance, style)
    }
}

/** How wide [text] is on one line. */
@Composable
internal fun textWidth(text: String, style: TextStyle): Dp {
    val measurer = rememberTextMeasurer()
    return with(LocalDensity.current) { measurer.measure(text, style, softWrap = false, maxLines = 1).size.width.toDp() }
}

/** Whether [text] is whole in two lines of [width], with no word broken. */
@Composable
private fun fitsTwoLines(text: String, style: TextStyle, width: Dp): Boolean {
    if (width <= 0.dp || text.split(' ').any { textWidth(it, style) > width }) return false
    val room = Constraints(maxWidth = with(LocalDensity.current) { width.roundToPx() })
    return !rememberTextMeasurer().measure(text, style, maxLines = 2, constraints = room).hasVisualOverflow
}

/**
 * The next maneuver in one line, as wide as its room: for the top of the dashboard's map, where the road ahead has to
 * stay in sight. The next traffic light ([lightM]) and the lanes are where [TurnCard] has them. What to do goes under the
 * distance where the two do not fit beside each other; on a small map the lanes take its place then, and always on a [low]
 * one, where the strip leaves little of the road.
 */
@Composable
fun TurnStrip(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, lightM: Float? = null, low: Boolean = false) {
    val small = LocalSmallOverlay.current
    val visibility = freshVisibility(fresh)
    BoxWithConstraints(modifier) {
        val side = if (small) 10.dp else 12.dp
        val gap = if (small) 8.dp else 10.dp
        val glyph = if (small) 28.dp else 36.dp
        val what = maneuverWords(turn.turn, turn.exit)
        val whatStyle = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 15.sp, lineHeight = if (small) 17.sp else 19.sp)
        val distance = distanceWords(turn.distanceM)
        val distanceStyle = TabularNumbers.copy(fontSize = if (small) 22.sp else 28.sp, lineHeight = if (small) 26.sp else 33.sp, fontWeight = FontWeight.Bold)
        val light = lightM?.let { distanceWords(it) }
        val lightStyle = TabularNumbers.copy(fontSize = if (small) 13.sp else 14.sp, lineHeight = if (small) 16.sp else 18.sp, fontWeight = FontWeight.SemiBold)
        val besides = (if (light != null) gap + textWidth(light, lightStyle) else 0.dp) + (if (turn.then != null) gap + thenWidth() else 0.dp)
        // The number of a roundabout's exit ends the longest of the words: it must not be cut.
        val beside = fitsTwoLines(what, whatStyle, maxWidth - side * 2 - glyph - gap * 2 - textWidth(distance, distanceStyle) - besides)
        val brief = turn.lanes.isNotEmpty() && (low || small && !beside)
        Panel(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, shape = CabShapes.button, elevation = OverlayElevation) {
            Column(Modifier.graphicsLayer { alpha = visibility.value }) {
                Row(
                    Modifier.padding(horizontal = side, vertical = if (small) 5.dp else 8.dp).then(if (brief) Modifier.semantics { contentDescription = what } else Modifier),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(gap),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, glyph)
                    val words: @Composable (String, Modifier) -> Unit = { text, wordsModifier ->
                        Text(text, wordsModifier, style = whatStyle, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                    val figure: @Composable () -> Unit = { Text(distance, style = distanceStyle, maxLines = 1, softWrap = false) }
                    when {
                        // The same two cases without a distance as on [TurnCard].
                        route.arrived && turn.turn == Turn.ARRIVE -> words(stringResource(R.string.nav_arrived), Modifier.weight(1f))
                        turn.turn.boards && turn.distanceM <= 0f -> words(what, Modifier.weight(1f))
                        beside && !brief -> {
                            figure()
                            words(what, Modifier.weight(1f))
                            turn.then?.let { ThenTurn(it, small = true) }
                        }
                        else -> Column(Modifier.weight(1f)) {
                            WithThen(turn.then, small = true, figure)
                            if (!brief) words(what, Modifier)
                        }
                    }
                    if (light != null) {
                        // In one line it makes the strip no taller than the distance does.
                        if (brief && turn.then == null) NextLightRow(light, lightStyle) else NextLightColumn(light, lightStyle, if (small) 16.dp else 20.dp)
                    }
                }
                if (turn.lanes.isNotEmpty()) LaneArrows(turn.lanes, turn.laneChoice, turn.turn, turn.arrow, if (small) 24.dp else 30.dp)
            }
        }
    }
}

/** A sign that is blue with a white line, as those over a motorway. What is under it (the map) takes no touch through it. */
@Composable
internal fun BlueSign(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    WithColors(BlueSignColors) {
        CompositionLocalProvider(LocalInk provides Cab.colors.ink) {
            Box(modifier.sign(Cab.colors.card, Cab.colors.edge).pointerInput(Unit) {}.padding(SignLineInset + SignLineWidth), propagateMinConstraints = true) { content() }
        }
    }
}

/**
 * The next maneuver on a [BlueSign], as wide as its room: the arrow and the distance, and under them what to do with the lanes
 * beside it on a darker ground, or under it where they are many. On a [low] screen such lanes take the place of the words.
 */
@Composable
fun TurnSign(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, lightM: Float? = null, low: Boolean = false) {
    val small = LocalSmallOverlay.current
    val visibility = freshVisibility(fresh)
    BlueSign(modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        BoxWithConstraints(Modifier.padding(horizontal = if (small) 9.dp else 15.dp, vertical = if (small) 6.dp else 13.dp).graphicsLayer { alpha = visibility.value }) {
            val lanes = turn.lanes
            val lane = if (small) 24.dp else 32.dp
            val lanesWidth = (lane + 12.dp) * lanes.size + 2.dp * (lanes.size - 1).coerceAtLeast(0)
            val lanesBeside = lanes.isNotEmpty() && lanesWidth <= maxWidth * 0.48f
            val brief = low && lanes.isNotEmpty() && !lanesBeside
            val what = maneuverWords(turn.turn, turn.exit)
            val gap = if (small) 10.dp else 14.dp
            val glyph = if (small) 34.dp else 54.dp
            val figure = TabularNumbers.copy(fontSize = if (small) 26.sp else 44.sp, lineHeight = if (small) 30.sp else 50.sp, fontWeight = FontWeight.Bold)
            val distance = distanceWords(turn.distanceM)
            val light = lightM?.let { distanceWords(it) }
            val lightStyle = TabularNumbers.copy(fontSize = if (small) 13.sp else 15.sp, lineHeight = if (small) 16.sp else 19.sp, fontWeight = FontWeight.SemiBold)
            val lightBeside = light != null && turn.then == null && glyph + gap * 2 + textWidth(distance, figure) + textWidth(light, lightStyle) <= maxWidth
            val words: @Composable (String, Modifier) -> Unit = { text, wordsModifier ->
                Text(text, wordsModifier, style = CabType.title.copy(fontSize = if (small) 15.sp else 20.sp, lineHeight = if (small) 18.sp else 24.sp), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            // The same two cases without a distance as on [TurnCard].
            val alone = if (route.arrived && turn.turn == Turn.ARRIVE) stringResource(R.string.nav_arrived) else what.takeIf { turn.turn.boards && turn.distanceM <= 0f }
            Column(verticalArrangement = Arrangement.spacedBy(if (small) 3.dp else 8.dp)) {
                Row(if (brief) Modifier.semantics { contentDescription = what } else Modifier, Arrangement.spacedBy(gap), Alignment.CenterVertically) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, glyph)
                    if (alone != null) words(alone, Modifier.weight(1f))
                    else Box(Modifier.weight(1f)) { WithThen(turn.then, small = true) { DistanceFigure(distance, figure) } }
                    if (light != null && lightBeside) NextLightColumn(light, lightStyle, if (small) 18.dp else 24.dp)
                }
                if (light != null && !lightBeside) NextLightRow(light, lightStyle)
                val said = alone == null && !brief
                if (said || lanesBeside) Row(horizontalArrangement = Arrangement.spacedBy(gap), verticalAlignment = Alignment.CenterVertically) {
                    if (said) words(what, Modifier.weight(1f)) else Spacer(Modifier.weight(1f))
                    if (lanesBeside) LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, lane, Modifier.width(lanesWidth).clip(CabShapes.inner), fill = false)
                }
                if (lanes.isNotEmpty() && !lanesBeside) LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, lane, Modifier.clip(CabShapes.inner))
            }
        }
    }
}

/**
 * The next maneuver in amber on black glass, as wide as its room: the arrow, the distance in segments and, past a line, the lanes or without
 * any what to do. What has no room there goes under them.
 */
@Composable
fun TurnDisplay(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, lightM: Float? = null) {
    val small = LocalSmallOverlay.current
    val visibility = freshVisibility(fresh)
    WithColors(VfdWayColors) {
        BoxWithConstraints(modifier) {
            val side = if (small) 10.dp else 14.dp
            val gap = if (small) 8.dp else 12.dp
            val glyph = if (small) 28.dp else 40.dp
            val figure = segmentHeight(if (small) 20.sp else 33.sp)
            val distance = distanceWords(turn.distanceM)
            // Counted a little too wide: a digit takes less, and a unit no more.
            val figureWidth = figure * 0.62f * distance.length
            val light = lightM?.let { distanceWords(it) }
            val lightStyle = TabularNumbers.copy(fontSize = if (small) 13.sp else 14.sp, lineHeight = if (small) 16.sp else 18.sp, fontWeight = FontWeight.SemiBold)
            val besides = (if (light != null) gap + maxOf(textWidth(light, lightStyle), 20.dp) else 0.dp) + (if (turn.then != null) gap + thenWidth() else 0.dp)
            val room = maxWidth - side * 2 - glyph - figureWidth - besides - gap * 3
            val lanes = turn.lanes
            val lane = if (small) 22.dp else 30.dp
            val lanesWidth = (lane + 12.dp) * lanes.size + 2.dp * (lanes.size - 1).coerceAtLeast(0)
            val what = maneuverWords(turn.turn, turn.exit)
            val whatStyle = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 15.sp, lineHeight = if (small) 17.sp else 19.sp)
            val words: @Composable (String, Modifier) -> Unit = { text, wordsModifier -> Text(text, wordsModifier, style = whatStyle, maxLines = 2, overflow = TextOverflow.Ellipsis) }
            // The same two cases without a distance as on [TurnCard].
            val alone = if (route.arrived && turn.turn == Turn.ARRIVE) stringResource(R.string.nav_arrived) else what.takeIf { turn.turn.boards && turn.distanceM <= 0f }
            val lanesBeside = lanes.isNotEmpty() && lanesWidth <= room
            val whatBeside = lanes.isEmpty() && fitsTwoLines(what, whatStyle, room)
            Panel(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
                Column(Modifier.graphicsLayer { alpha = visibility.value }) {
                    Row(
                        Modifier.height(IntrinsicSize.Min).padding(horizontal = side, vertical = if (small) 6.dp else 10.dp).then(if (alone == null && !whatBeside && lanes.isNotEmpty()) Modifier.semantics { contentDescription = what } else Modifier),
                        Arrangement.spacedBy(gap), Alignment.CenterVertically,
                    ) {
                        ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, glyph)
                        if (alone != null) {
                            words(alone, Modifier.weight(1f))
                        } else {
                            SegmentWords(distance, figure, VfdAmber, VfdAmberOff)
                            turn.then?.let { ThenTurn(it, small = true) }
                            if (light != null) NextLightColumn(light, lightStyle, if (small) 16.dp else 20.dp)
                            if (lanesBeside || whatBeside) Spacer(Modifier.width(1.5.dp).fillMaxHeight().background(Cab.colors.edge))
                            if (lanesBeside) Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, lane, Modifier.width(lanesWidth), fill = false) }
                            if (whatBeside) words(what, Modifier.weight(1f))
                        }
                    }
                    if (alone == null && lanes.isEmpty() && !whatBeside) words(what, Modifier.padding(start = side, end = side, bottom = if (small) 6.dp else 10.dp))
                    if (lanes.isNotEmpty() && !lanesBeside) LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, lane)
                }
            }
        }
    }
}

/**
 * The next maneuver on a black plate, as wide as its room: the arrow in magenta beside the distance, and past a line the lanes, which say what
 * to do. Without any it is said in words under the distance. When it is [brief] the arrow and the distance are all.
 */
@Composable
fun TurnPlate(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, lightM: Float? = null, brief: Boolean = false) {
    val small = LocalSmallOverlay.current
    val visibility = freshVisibility(fresh)
    WithColors(CockpitWayColors) {
        Panel(modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
            Column(Modifier.graphicsLayer { alpha = visibility.value }) {
                val side = if (small) 10.dp else 14.dp
                val gap = if (small) 8.dp else 14.dp
                val lanes = if (brief) emptyList() else turn.lanes
                val what = maneuverWords(turn.turn, turn.exit)
                val words: @Composable (String, Modifier) -> Unit = { text, wordsModifier ->
                    Text(text, wordsModifier, style = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 16.sp, lineHeight = if (small) 17.sp else 20.sp), maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                // The same two cases without a distance as on [TurnCard].
                val alone = if (route.arrived && turn.turn == Turn.ARRIVE) stringResource(R.string.nav_arrived) else what.takeIf { turn.turn.boards && turn.distanceM <= 0f }
                BoxWithConstraints(Modifier.padding(horizontal = side, vertical = if (brief) 2.dp else if (small) 5.dp else 9.dp)) {
                    val glyph = if (brief) 20.dp else if (small) 28.dp else 40.dp
                    val distance = distanceWords(turn.distanceM)
                    val figure = TabularNumbers.copy(fontSize = if (brief) 17.sp else if (small) 22.sp else 34.sp, lineHeight = if (brief) 20.sp else if (small) 26.sp else 40.sp, fontWeight = FontWeight.Bold)
                    val light = lightM?.takeUnless { brief }?.let { distanceWords(it) }
                    val lightStyle = TabularNumbers.copy(fontSize = if (small) 13.sp else 14.sp, lineHeight = if (small) 16.sp else 18.sp, fontWeight = FontWeight.SemiBold)
                    val lightBeside = light != null && turn.then == null && glyph + gap * 2 + textWidth(distance, figure) + textWidth(light, lightStyle) <= maxWidth
                    Row(if (brief || lanes.isNotEmpty()) Modifier.semantics { contentDescription = what } else Modifier, Arrangement.spacedBy(gap), Alignment.CenterVertically) {
                        ManeuverGlyph(turn.turn, turn.exit, Cab.colors.accent, glyph)
                        if (alone != null) words(alone, Modifier.weight(1f))
                        else Column(Modifier.weight(1f)) {
                            WithThen(turn.then, small = true) { DistanceFigure(distance, figure, Cab.colors.inkQuiet) }
                            if (light != null && !lightBeside) NextLightRow(light, lightStyle)
                            if (lanes.isEmpty() && !brief) words(what, Modifier)
                        }
                        if (light != null && lightBeside) NextLightColumn(light, lightStyle, if (small) 16.dp else 20.dp)
                    }
                }
                if (lanes.isNotEmpty()) {
                    Spacer(Modifier.fillMaxWidth().height(1.5.dp).background(Cab.colors.edge))
                    WithColors(CockpitLaneColors) { LaneArrows(lanes, turn.laneChoice, turn.turn, turn.arrow, if (small) 22.dp else 32.dp) }
                }
            }
        }
    }
}

/** A distance on one line, its unit smaller than the figure and in a color of its own if it has one. */
@Composable
private fun DistanceFigure(distance: String, style: TextStyle, unitInk: Color = Cab.colors.ink) {
    val figure = distance.trimEnd { !it.isDigit() }.ifEmpty { distance }
    val unit = distance.removePrefix(figure).trim()
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(figure, Modifier.alignByBaseline(), style = style, maxLines = 1, softWrap = false)
        if (unit.isNotEmpty()) Text(unit, Modifier.alignByBaseline(), style = style.copy(fontSize = style.fontSize * 0.6f), color = unitInk, maxLines = 1, softWrap = false)
    }
}

/** The [distance] to a maneuver and, on the same line where there is room, what comes right after it. */
@Composable
private fun WithThen(then: Then?, small: Boolean, distance: @Composable () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(if (small) 10.dp else 16.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        distance()
        if (then != null) ThenTurn(then, small)
    }
}

/** "Then" and the arrow of the maneuver that follows another one closely. */
@Composable
private fun ThenTurn(then: Then, small: Boolean) {
    val what = maneuverWords(then.turn, then.exit)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(stringResource(R.string.nav_then), style = thenStyle(small), maxLines = 1, softWrap = false)
        Box(Modifier.clearAndSetSemantics { contentDescription = what }) {
            ManeuverGlyph(then.turn, then.exit, Cab.colors.ink, if (small) 24.dp else 32.dp)
        }
    }
}

private fun thenStyle(small: Boolean) = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 18.sp)

/** How wide a small [ThenTurn] is. */
@Composable
private fun thenWidth(): Dp = textWidth(stringResource(R.string.nav_then), thenStyle(small = true)) + 4.dp + 24.dp

@Composable
private fun maneuverWords(turn: Turn, exit: Int): String {
    if (turn == Turn.ROUNDABOUT && exit > 0) return stringResource(R.string.nav_maneuver_roundabout_exit, exit)
    return stringResource(
        when (turn) {
            Turn.LEFT -> R.string.nav_maneuver_left
            Turn.RIGHT -> R.string.nav_maneuver_right
            Turn.SLIGHT_LEFT -> R.string.nav_maneuver_slight_left
            Turn.SLIGHT_RIGHT -> R.string.nav_maneuver_slight_right
            Turn.SHARP_LEFT -> R.string.nav_maneuver_sharp_left
            Turn.SHARP_RIGHT -> R.string.nav_maneuver_sharp_right
            Turn.UTURN -> R.string.nav_maneuver_uturn
            Turn.FERRY -> R.string.nav_maneuver_ferry
            Turn.TRAIN -> R.string.nav_maneuver_train
            Turn.CROSSING -> R.string.nav_maneuver_crossing
            Turn.KEEP_LEFT -> R.string.nav_maneuver_keep_left
            Turn.KEEP_RIGHT -> R.string.nav_maneuver_keep_right
            Turn.EXIT_LEFT -> R.string.nav_maneuver_exit_left
            Turn.EXIT_RIGHT -> R.string.nav_maneuver_exit_right
            Turn.STRAIGHT -> R.string.nav_maneuver_straight
            Turn.ROUNDABOUT -> R.string.nav_maneuver_roundabout
            Turn.ARRIVE -> R.string.nav_maneuver_arrive
            Turn.UNKNOWN -> R.string.nav_maneuver_unknown
        },
    )
}
