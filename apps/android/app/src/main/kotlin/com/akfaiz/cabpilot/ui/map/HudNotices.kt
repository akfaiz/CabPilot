package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.TripWarning
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.FuelGlyph
import com.akfaiz.cabpilot.ui.components.CARD_SHARE
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.LocalOverlayLook
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.MapsGlyph
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.OverlayLook
import com.akfaiz.cabpilot.ui.components.RestGlyph
import com.akfaiz.cabpilot.ui.components.TrafficLightPill
import com.akfaiz.cabpilot.ui.components.TurnCard
import com.akfaiz.cabpilot.ui.components.TurnDisplay
import com.akfaiz.cabpilot.ui.components.TurnPlate
import com.akfaiz.cabpilot.ui.components.TurnSign
import com.akfaiz.cabpilot.ui.components.TurnStrip
import com.akfaiz.cabpilot.ui.components.tripWarningWords
import kotlinx.coroutines.delay

/** The next turn, and under it what there is to say. */
@Composable
internal fun TurnAndNotices(hud: Hud, fit: HudFit, modifier: Modifier = Modifier) {
    Column(modifier.topCards(hud), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        NextTurn(hud, fit)
        if (fit.lightApart) NextLight(hud.drive)
        Notices(hud)
    }
}

/** Tells how far down the cards along the top reach. */
internal fun Modifier.topCards(hud: Hud): Modifier = onPlaceInRoot { hud.places.topCards = it.bottom }

/** The next turn, while there is one: a card on the map, a strip on the dashboard, a sign among road signs, in segments on the VFD one, or a plate in the cockpit. */
@Composable
internal fun NextTurn(hud: Hud, fit: HudFit) {
    val turn = hud.drive.turn
    val route = hud.drive.route
    // The card keeps its last words while it leaves, so it never collapses mid-motion.
    var lastTurn by remember { mutableStateOf(turn) }
    var lastRoute by remember { mutableStateOf(route) }
    var lastLight by remember { mutableStateOf(hud.drive.lightM) }
    if (turn != null) {
        lastTurn = turn
        lastLight = hud.drive.lightM
    }
    if (route != null) lastRoute = route
    AnimatedVisibility(
        visible = turn != null && route != null,
        enter = fadeIn(tween(220)) + expandVertically(tween(240), clip = false),
        exit = fadeOut(tween(140)) + shrinkVertically(tween(180), clip = false),
    ) {
        val shownTurn = lastTurn
        val shownRoute = lastRoute
        if (shownTurn != null && shownRoute != null) HudScale(if (hud.room.dashboard || LocalSmallOverlay.current) 1f else CARD_SHARE) {
            // The room under the strip leaves with it.
            if (LocalOverlayLook.current == OverlayLook.VFD) TurnDisplay(shownTurn, shownRoute, Modifier.padding(bottom = 8.dp), hud.drive.fresh, lastLight)
            else if (LocalOverlayLook.current == OverlayLook.COCKPIT) TurnPlate(shownTurn, shownRoute, Modifier.padding(bottom = 8.dp), hud.drive.fresh, lastLight, brief = fit.short && hud.state.preview != null)
            else if (LocalOverlayLook.current == OverlayLook.SIGN) TurnSign(shownTurn, shownRoute, Modifier.padding(bottom = 8.dp), hud.drive.fresh, lastLight, low = fit.short)
            else if (hud.room.dashboard) TurnStrip(shownTurn, shownRoute, Modifier.padding(bottom = 8.dp), hud.drive.fresh, lastLight, low = fit.short)
            else TurnCard(shownTurn, shownRoute, fresh = hud.drive.fresh, lightM = lastLight.takeUnless { fit.lightApart }, low = fit.short && !fit.wide, leftOnly = fit.lightApart)
        }
    }
}

/** How far to the next traffic light on the route, where the turn does not say it itself. The pill keeps its last distance while it leaves. */
@Composable
internal fun NextLight(drive: Drive) {
    var last by remember { mutableStateOf(drive.lightM) }
    if (drive.lightM != null) last = drive.lightM
    Appear(drive.lightM != null) { last?.let { HudScale { TrafficLightPill(it, drive.fresh) } } }
}

/**
 * What stands under the turn, or beside it on a short screen: what there is to say, and the stops to offer. What a red
 * reading or a stop on offer says as well is not kept over the road: a red reading is explained once, for as long as news
 * is, and the button of a stop says it alone.
 */
@Composable
internal fun Notices(hud: Hud) {
    val state = hud.state
    val all = said(hud)
    Forget(state, all)
    for (one in all) {
        val offered = one.about != null && one.about in hud.offers
        Banner(one.words.takeUnless { offered || (one.brief && it in state.told) }, one.problem, one.brief, one.action)
        Telling(state, one.words.takeIf { one.brief })
    }
    // One that does not fit is left out.
    if (hud.offers.isNotEmpty()) WhatFits(8.dp) {
        for (kind in hud.offers) {
            ActionButton(
                stringResource(if (kind == StopKind.FUEL) R.string.nav_find_fuel else R.string.nav_find_rest),
                onClick = { hud.actions.lookUp(kind) },
                enabled = !hud.state.lookingUp,
                elevated = true,
            ) { tint -> if (kind == StopKind.FUEL) FuelGlyph(tint, 22.dp) else RestGlyph(tint, 22.dp) }
        }
    }
}

/**
 * Something to say in a [Banner]; null [words] have nothing to say. [lasting] is what stays true for long; [passing] is news,
 * which goes by itself. A stop of the kind it is [about] would settle it. What is [brief] a reading or a stop on offer says too.
 */
internal class Said(val words: String?, val problem: Boolean = false, val lasting: Boolean = false, val passing: Boolean = false, val about: StopKind? = null, val brief: Boolean = false, val action: (@Composable () -> Unit)? = null)

/** All that can be said, always as many and in the order of their weight. */
@Composable
internal fun said(hud: Hud): List<Said> {
    val drive = hud.drive
    val readings = drive.readings
    val live = drive.live
    // It brings the truck back, so it is said first and in place of why the truck is gone; otherwise the drive comes first.
    val update = updateSaid(hud.update, mismatch = drive.notice == MapNotice.MISMATCH)
    val updateFirst = saysMismatch(drive.notice, hud.update)
    return listOf(
        if (updateFirst) update else Said(noticeWords(drive.notice), action = mapAction(hud)),
        Said(routeWords(drive.routeStatus), action = routeAction(hud)),
        Said(hud.state.problem?.asString(), problem = true),
        Said(hud.state.stopProblem?.asString(), problem = true),
        Said(live.routeProblem?.asString(), problem = true),
    ) + GameEventKind.entries.map { kind ->
        Said(drive.news.lastOrNull { it.kind == kind }?.takeIf { readings.shows(TelemetryWidget.EVENTS) }?.let { eventWords(it, drive.game) }, passing = true)
    } + TripWarning.entries.map { warning ->
        val about = when (warning) {
            TripWarning.DEADLINE -> null
            TripWarning.SLEEP -> StopKind.REST
            TripWarning.FUEL -> StopKind.FUEL
        }
        Said(if (warning in readings.warnings) tripWarningWords(warning, readings.electric) else null, lasting = true, about = about, brief = about != null || readings.showsJob)
    } + // Last, as they stand for the whole drive: where only one is said they must not hide the others.
        (if (updateFirst) Said(null) else update) +
        Said(if (drive.unguided) stringResource(R.string.nav_pc_too_old) else null, lasting = true)
}

/**
 * The first of [all] that has something to say. With [onlyOnce], where it stands in the way of something else, what lasts
 * is said for as long as news is, and again only when it comes back after a while.
 */
@Composable
internal fun firstSaid(state: MapScreenState, all: List<Said>, onlyOnce: Boolean): Said? {
    Forget(state, all)
    val first = all.firstOrNull { it.words != null && !(onlyOnce && it.lasting && it.words in state.told) }
    Telling(state, first?.words?.takeIf { onlyOnce && first.lasting })
    return first
}

/** Counts [words] as told once they have stood for as long as news does. */
@Composable
private fun Telling(state: MapScreenState, words: String?) = LaunchedEffect(words) {
    if (words != null) {
        delay(NEWS_MS)
        state.told += words
    }
}

/** What is over for a while may be told again. */
@Composable
private fun Forget(state: MapScreenState, all: List<Said>) {
    val standing = all.filter { it.lasting }.mapNotNull { it.words }.toSet()
    LaunchedEffect(standing) {
        // The fuel's range wavers: what is gone for a moment is not news when it is back.
        delay(FORGET_MS)
        state.told = state.told intersect standing
    }
}

private const val FORGET_MS = 60_000L

/** Another map is chosen here, where it is found to be the wrong one; otherwise the maps are in Settings. */
private fun mapAction(hud: Hud): (@Composable () -> Unit)? {
    if (hud.drive.notice != MapNotice.MISMATCH) return null
    return { ActionButton(stringResource(R.string.map_choose_other), hud.actions.onMaps, kind = ActionKind.QUIET) { tint -> MapsGlyph(tint) } }
}

/** What cannot be reached stands in the way of the rest until it goes: the stop added last, or the point. */
private fun routeAction(hud: Hud): (@Composable () -> Unit)? {
    val stuck = hud.drive.live.route?.takeIf { hud.drive.routeStatus == RouteStatus.NO_ROUTE && hud.drive.connected } ?: return null
    val last = stuck.vias.lastOrNull()
    return when {
        last != null -> ({ ActionButton(stringResource(R.string.nav_remove_last_stop), { hud.actions.onRemoveStop(last.id) }, kind = ActionKind.QUIET) })
        stuck.destination?.source == DestinationSource.USER -> ({ ActionButton(stringResource(R.string.nav_clear_description), hud.actions.onClearDestination, kind = ActionKind.QUIET) })
        else -> null
    }
}

/**
 * A banner that eases in under the status chip, and out again, when there is something to say. What a reading says too ([brief]) is
 * left out where there is no height for all of it.
 */
@Composable
internal fun Banner(words: String?, problem: Boolean = false, brief: Boolean = false, action: (@Composable () -> Unit)? = null) {
    var last by remember { mutableStateOf(words) }
    var lastAction by remember { mutableStateOf(action) }
    if (words != null) {
        last = words
        lastAction = action
    }
    AnimatedVisibility(
        visible = words != null,
        enter = fadeIn(tween(200)) + expandVertically(tween(220)),
        exit = fadeOut(tween(140)) + shrinkVertically(tween(180)),
    ) {
        last?.let { HudScale { NoticeBanner(it, if (brief) Modifier.wholeOrNot() else Modifier, problem, lastAction) } }
    }
}

/** Not drawn where it would be cut off at the bottom. */
private fun Modifier.wholeOrNot(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(minHeight = 0, maxHeight = Constraints.Infinity))
    if (placeable.height > constraints.maxHeight) layout(0, 0) {} else layout(placeable.width, placeable.height) { placeable.place(0, 0) }
}

/** A column of what can be drawn whole in the room there is: what would be cut off, or break in the middle of a word, is not drawn. */
@Composable
private fun WhatFits(gap: Dp, content: @Composable () -> Unit) {
    Layout(content) { measurables, constraints ->
        var height = 0
        val placed = measurables.mapNotNull { one ->
            if (one.minIntrinsicWidth(Constraints.Infinity) > constraints.maxWidth) return@mapNotNull null
            val placeable = one.measure(Constraints(maxWidth = constraints.maxWidth))
            val top = if (height == 0) 0 else height + gap.roundToPx()
            if (top + placeable.height > constraints.maxHeight) return@mapNotNull null
            height = top + placeable.height
            placeable to top
        }
        layout(placed.maxOfOrNull { it.first.width } ?: 0, height) {
            placed.forEach { (placeable, top) -> placeable.placeRelative(0, top) }
        }
    }
}

@Composable
private fun noticeWords(notice: MapNotice): String? = when (notice) {
    MapNotice.NONE -> null
    MapNotice.UNKNOWN_MAP -> stringResource(R.string.map_notice_unknown)
    MapNotice.UNKNOWN_MAP_WHILE_DRIVING -> stringResource(R.string.map_notice_unknown_game)
    MapNotice.MISMATCH -> stringResource(R.string.map_notice_mismatch)
    MapNotice.WAITING -> stringResource(R.string.map_notice_waiting)
    MapNotice.OUTSIDE -> stringResource(R.string.map_notice_outside)
}

@Composable
private fun routeWords(status: RouteStatus?): String? = when (status) {
    RouteStatus.NO_ROUTE -> stringResource(R.string.nav_no_route)
    RouteStatus.NO_ROUTE_DATA -> stringResource(R.string.nav_no_route_data)
    else -> null
}
