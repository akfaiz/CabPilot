package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.Then
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/**
 * The next maneuver: its arrow, how far to it, what to do there and the lanes to do it from. On a [low] screen, where
 * other things stand right under it, the lanes take the place of the words, so that it grows no taller for them.
 */
@Composable
fun TurnCard(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, tight: Boolean = false, low: Boolean = false) {
    // Its width is its room, up to 440 dp; where that is under 260 dp, or [tight], the card draws smaller.
    BoxWithConstraints(modifier.widthIn(max = 440.dp)) {
        val small = LocalSmallOverlay.current
        // Nor is it ever cut where a short screen leaves less than its two lines take.
        val lowLanes = low && turn.lanes.isNotEmpty()
        val compact = !small && (tight || lowLanes || maxWidth < 260.dp || maxHeight < 36.dp + 70.dp * LocalDensity.current.fontScale)
        // The lanes say it with the big arrow where there is no height for the words as well.
        val brief = lowLanes || (turn.lanes.isNotEmpty() && maxHeight < 80.dp + 70.dp * LocalDensity.current.fontScale)
        val what = maneuverWords(turn.turn, turn.exit)
        val side = if (small) 14.dp else if (compact) 12.dp else 20.dp
        val laneSize = minOf(if (small || lowLanes) 28.dp else if (compact) 34.dp else 46.dp, (maxWidth - side * 2) / maxOf(turn.lanes.size, 1))
        // The figures are old once the PC has gone quiet: dimmed as the dials' are, never as if they were current.
        val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "turnCardFresh")
        Panel(
            Modifier.widthIn(min = if (small) 0.dp else minOf(260.dp, maxWidth)).semantics(mergeDescendants = true) {},
            shape = if (small) CabShapes.button else CabShapes.card,
            elevation = OverlayElevation,
        ) {
            Column(
                Modifier.padding(horizontal = side, vertical = if (small) 8.dp else if (compact) 12.dp else 18.dp).graphicsLayer { alpha = visibility.value },
                verticalArrangement = Arrangement.spacedBy(if (small || compact) 4.dp else 10.dp),
            ) {
                Row(
                    if (brief) Modifier.semantics { contentDescription = what } else Modifier,
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (small) 12.dp else if (compact) 10.dp else 22.dp),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, if (small) 32.dp else if (compact) 44.dp else 56.dp)
                    // There, with no turn left to take: a distance would only contradict it.
                    if (route.arrived && turn.turn == null) {
                        Text(stringResource(R.string.nav_arrived), style = if (small) CabType.title else CabType.screen, maxLines = 2)
                    } else if (turn.turn?.boards == true && turn.distanceToManeuverM <= 0.0) {
                        // At the terminal or aboard: there is no distance left to drive to it.
                        Text(maneuverWords(turn.turn, turn.exit), style = CabType.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    } else Column {
                        WithThen(turn.then, small || compact) {
                            // Never wrapped or cut: "13" for 130 m would be wrong, and the unit is part of the figure.
                            Text(
                                distanceWords(turn.distanceToManeuverM.toFloat()),
                                style = TabularNumbers.copy(
                                    fontSize = if (small) 22.sp else if (compact) 32.sp else 38.sp,
                                    lineHeight = if (small) 26.sp else if (compact) 36.sp else 42.sp,
                                    fontWeight = FontWeight.Bold,
                                ),
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                        // Only what to do. Where the route ends is said with the arrival, not as if it were this exit's sign.
                        if (!brief) Text(
                            what,
                            style = CabType.title.copy(
                                fontWeight = FontWeight.Normal,
                                fontSize = if (small) 15.sp else if (compact) 17.sp else 22.sp,
                                lineHeight = if (small) 20.sp else if (compact) 22.sp else 28.sp,
                            ),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (turn.lanes.isNotEmpty()) LaneArrows(turn.lanes, turn.turn, turn.arrow, laneSize)
            }
        }
    }
}

/**
 * The next maneuver in one line, as wide as its room: for the top of the dashboard's map, where the road ahead has to
 * stay in sight. What to do goes under the distance where the two do not fit beside each other.
 */
@Composable
fun TurnStrip(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true) {
    val small = LocalSmallOverlay.current
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "turnStripFresh")
    BoxWithConstraints(modifier) {
        // The number of a roundabout's exit ends the longest of the words: it must not be cut.
        val words = (if (small) 220.dp else 260.dp) + (if (turn.then != null) 70.dp else 0.dp)
        val stacked = maxWidth < words * LocalDensity.current.fontScale
        val side = if (small) 10.dp else 12.dp
        val laneSize = minOf(if (small) 28.dp else 34.dp, (maxWidth - side * 2) / maxOf(turn.lanes.size, 1))
        Panel(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, shape = CabShapes.button, elevation = OverlayElevation) {
            Column(Modifier.padding(horizontal = side, vertical = if (small) 5.dp else 8.dp).graphicsLayer { alpha = visibility.value }) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (small) 8.dp else 10.dp),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, if (small) 28.dp else 36.dp)
                    val what: @Composable (String, Modifier) -> Unit = { text, wordsModifier ->
                        Text(
                            text,
                            wordsModifier,
                            style = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 15.sp, lineHeight = if (small) 17.sp else 19.sp),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    val distance: @Composable () -> Unit = {
                        Text(
                            distanceWords(turn.distanceToManeuverM.toFloat()),
                            style = TabularNumbers.copy(fontSize = if (small) 22.sp else 28.sp, lineHeight = if (small) 26.sp else 33.sp, fontWeight = FontWeight.Bold),
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                    when {
                        // The same two cases without a distance as on [TurnCard].
                        route.arrived && turn.turn == null -> what(stringResource(R.string.nav_arrived), Modifier)
                        turn.turn?.boards == true && turn.distanceToManeuverM <= 0.0 -> what(maneuverWords(turn.turn, turn.exit), Modifier)
                        stacked -> Column {
                            WithThen(turn.then, small = true, distance)
                            what(maneuverWords(turn.turn, turn.exit), Modifier)
                        }
                        else -> {
                            distance()
                            what(maneuverWords(turn.turn, turn.exit), Modifier.weight(1f))
                            turn.then?.let { ThenTurn(it, small = true) }
                        }
                    }
                }
                if (turn.lanes.isNotEmpty()) LaneArrows(turn.lanes, turn.turn, turn.arrow, laneSize)
            }
        }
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
        Text(stringResource(R.string.nav_then), style = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 18.sp), maxLines = 1, softWrap = false)
        Box(Modifier.clearAndSetSemantics { contentDescription = what }) {
            ManeuverGlyph(then.turn, then.exit, Cab.colors.ink, if (small) 24.dp else 32.dp)
        }
    }
}

@Composable
private fun maneuverWords(turn: Turn?, exit: Int): String {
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
            null -> R.string.nav_maneuver_arrive
        },
    )
}
