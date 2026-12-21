package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Text
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.ui.components.OverlayShape
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.ui.components.CompassGlyph
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.TelemetryBar
import com.akfaiz.cabpilot.ui.components.TurnCard
import com.akfaiz.cabpilot.ui.theme.MapOverlayTheme
import kotlin.math.roundToInt
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceSession
import com.akfaiz.cabpilot.ui.components.VoiceGlyph
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.presentation.destinationAt
import com.akfaiz.cabpilot.core.presentation.routeOnMap
import com.akfaiz.cabpilot.core.presentation.noticeFor
import com.akfaiz.cabpilot.ui.components.MapsGlyph
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.OverlayButton
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.RecenterGlyph
import com.akfaiz.cabpilot.ui.components.SearchGlyph
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.StatusChip
import com.akfaiz.cabpilot.ui.statusLabel

/**
 * The map, full screen, with the controls floating over it as in a navigation app: the state at the top, the
 * buttons at the side, speed at the bottom. The marker obeys the same identity and freshness rules as ever
 * (`VectorManifest.liveMarker`); the banner under the state says why a truck is hidden.
 */
@Composable
fun MapScreen(
    pkg: VectorPackage,
    live: LiveState,
    headingUpByDefault: Boolean,
    showSecretRoads: Boolean,
    onMaps: () -> Unit,
    onSettings: () -> Unit,
    onSetDestination: (x: Double, z: Double, label: String?) -> Unit,
    onClearDestination: () -> Unit,
    onFindStop: (StopKind) -> Unit,
    onSearch: (query: String) -> Unit,
) {
    val manifest = pkg.manifest
    var following by rememberSaveable { mutableStateOf(true) }
    var headingUp by rememberSaveable(headingUpByDefault) { mutableStateOf(headingUpByDefault) }
    var problem by remember { mutableStateOf<UiText?>(null) }
    // Counts the compass presses that only turn the map back to north.
    var northRequest by remember { mutableIntStateOf(0) }
    // The camera's bearing, for the compass. Only the compass reads it, while drawing.
    var bearing by remember { mutableFloatStateOf(0f) }
    // A flat map turned by hand: the compass straightens it before it changes anything else.
    val turnedByHand by remember { derivedStateOf { !following && !headingUp && !Display.isNorth(bearing) } }

    val fresh = live.isFresh
    val marker = manifest.liveMarker(live.snapshot, fresh)
    val notice = manifest.noticeFor(live.snapshot, fresh, marker)
    val (statusWords, statusColor) = statusLabel(live)
    val route = manifest.routeOnMap(live.snapshot, live.route, fresh)

    // Turn by turn: the turns of the route the PC sent. Only on the map the game runs.
    val guidance = remember { GuidanceSession() }
    LaunchedEffect(guidance, route != null, live.route?.revision) { guidance.setRoute(if (route != null) live.route else null) }
    val snapshot = live.snapshot
    LaunchedEffect(guidance, snapshot?.sequence, fresh) {
        if (fresh && route != null && snapshot != null) guidance.onSnapshot(snapshot)
    }
    val turn by guidance.state.collectAsStateWithLifecycle()
    var navigating by rememberSaveable { mutableStateOf(false) }
    var voiceOn by rememberSaveable { mutableStateOf(false) }
    Voice(turn?.spoken, voiceOn)
    // A route that cannot be drawn says why, when the game does run this map.
    val routeNotice = if (manifest.matchesMap(live.snapshot)) live.route?.status else null

    val vehicle = live.snapshot?.vehicle
    val speedKmh = vehicle?.speedMps?.let { Display.speedKmh(it) }
    val limitKmh = live.snapshot?.navigation?.speedLimitMps?.takeIf { it > 0f }?.let { Display.speedKmh(it) }
    val readings = Readings(
        speed = speedKmh?.toString() ?: "–",
        speedLimit = limitKmh?.toString(),
        overLimit = Display.isOverLimit(speedKmh, limitKmh),
        gear = Display.gearLabel(vehicle?.gear).let { if ((vehicle?.gear ?: 0) > 0) "D$it" else it },
        fuel = Display.fuelPercent(vehicle?.fuelLiters, vehicle?.fuelCapacityLiters)?.let { stringResource(R.string.fuel_percent, it) }
            ?: vehicle?.fuelLiters?.let { stringResource(R.string.fuel_liters, it.roundToInt()) } ?: "–",
        fuelRangeKm = vehicle?.fuelRangeKm?.takeIf { it > 0f }?.roundToInt(),
        lowFuel = vehicle?.fuelWarning == true,
        sleepMinutes = vehicle?.restStopMinutes,
        breakMinutes = vehicle?.mandatoryBreakMinutes,
    )
    val game = live.snapshot?.game?.takeIf { it != GameKind.UNKNOWN }?.wire?.uppercase()
    val status = if (game == null) statusWords else stringResource(R.string.map_status_line, game, statusWords)

    Box(Modifier.fillMaxSize()) {
        VectorMapView(
            pkg = pkg,
            marker = marker,
            following = following,
            onFollowingChange = { following = it },
            headingUp = headingUp,
            northRequest = northRequest,
            onProblem = { problem = it },
            modifier = Modifier.fillMaxSize(),
            route = route,
            onBearingChange = { bearing = it },
            showSecretRoads = showSecretRoads,
            followZoom = Display.followZoom(speedKmh, turn?.distanceToManeuverM),
            onLongPress = { lon, lat ->
                // Only on the map the game runs, and only while the PC is there to answer.
                if (live.link == LinkState.CONNECTED) {
                    manifest.destinationAt(live.snapshot, lon, lat)?.let { onSetDestination(it.x, it.z, null) }
                }
            },
        )

        // Nothing here but the cards and buttons takes a touch: the rest of the screen is the map's.
        MapOverlayTheme {
            BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
                val wide = maxWidth >= 600.dp
                Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            // The card keeps its last words while it leaves, so it never collapses mid-motion.
                            var lastTurn by remember { mutableStateOf(turn) }
                            var lastRoute by remember { mutableStateOf(route) }
                            if (turn != null) lastTurn = turn
                            if (route != null) lastRoute = route
                            AnimatedVisibility(
                                visible = turn != null && route != null,
                                enter = fadeIn(tween(220)) + expandVertically(tween(240)),
                                exit = fadeOut(tween(140)) + shrinkVertically(tween(180)),
                            ) {
                                val shownTurn = lastTurn
                                val shownRoute = lastRoute
                                if (shownTurn != null && shownRoute != null) TurnCard(shownTurn, shownRoute)
                            }
                            Banner(noticeWords(notice))
                            Banner(
                                when (routeNotice) {
                                    RouteStatus.NO_ROUTE -> stringResource(R.string.nav_no_route)
                                    RouteStatus.NO_ROUTE_DATA -> stringResource(R.string.nav_no_route_data)
                                    else -> null
                                },
                            )
                            Problem(problem)
                            Problem(live.routeProblem)
                            val warnings = Display.tripWarnings(
                                // Nothing to warn of once there.
                                route?.takeUnless { it.arrived }?.game,
                                live.snapshot?.gameTimeMinutes,
                                live.snapshot?.job?.deliveryTimeMinutes,
                                readings.sleepMinutes,
                                vehicle?.fuelRangeKm,
                            )
                            for (warning in TripWarning.entries) {
                                Banner(if (warning in warnings) tripWarningWords(warning) else null)
                            }
                            // Not while already led to a chosen point, and only while the PC can be asked.
                            val canAsk = live.link == LinkState.CONNECTED && marker != null && route?.source != DestinationSource.USER
                            val stops = if (canAsk) Display.stopsToOffer(readings.lowFuel, readings.sleepMinutes, readings.breakMinutes) else emptyList()
                            for (kind in stops) {
                                val words = stringResource(if (kind == StopKind.FUEL) R.string.nav_find_fuel else R.string.nav_find_rest)
                                FilledTonalButton(onClick = { onFindStop(kind) }, shape = OverlayShape) { Text(words) }
                            }
                        }
                        val pulsing = live.link == LinkState.CONNECTING || live.link == LinkState.WAITING_TO_RETRY
                        val places: @Composable () -> Unit = {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OverlayButton(stringResource(R.string.map_action_navigate), { navigating = true }) { tint -> SearchGlyph(tint) }
                                OverlayButton(stringResource(R.string.map_action_maps), onMaps) { tint -> MapsGlyph(tint) }
                                OverlayButton(stringResource(R.string.map_action_settings), onSettings) { tint -> SettingsGlyph(tint) }
                            }
                        }
                        if (wide) {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                places()
                                StatusChip(status, statusColor, pulsing = pulsing)
                            }
                        } else {
                            Column(Modifier.widthIn(max = 200.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                StatusChip(status, statusColor, pulsing = pulsing)
                                places()
                            }
                        }
                    }

                    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                        val buttons: @Composable () -> Unit = {
                            // Only after the map was moved by hand; a press goes back to the truck. First, so
                            // the other buttons stay where they are when it comes and goes.
                            Appear(visible = marker != null && !following) {
                                OverlayButton(stringResource(R.string.map_action_recenter), { following = true }) { tint -> RecenterGlyph(tint) }
                            }
                            OverlayButton(
                                description = stringResource(
                                    when {
                                        headingUp || turnedByHand -> R.string.map_action_north_up
                                        following -> R.string.map_action_heading_up
                                        else -> R.string.map_action_tilt
                                    },
                                ),
                                // Only the way the map is looked at. Going back to the truck is the Recenter button's.
                                onClick = { if (turnedByHand) northRequest++ else headingUp = !headingUp },
                            ) { tint -> CompassGlyph({ bearing }, tint) }
                            Appear(visible = route != null) {
                                OverlayButton(
                                    description = stringResource(if (voiceOn) R.string.nav_voice_off else R.string.nav_voice_on),
                                    onClick = { voiceOn = !voiceOn },
                                    emphasized = voiceOn,
                                ) { tint -> VoiceGlyph(voiceOn, tint) }
                            }
                        }
                        // A short screen has no room for a column of buttons above the bar.
                        if (maxHeight >= 240.dp) {
                            Column(Modifier.align(Alignment.BottomEnd), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.End) { buttons() }
                        } else {
                            Row(Modifier.align(Alignment.BottomEnd), horizontalArrangement = Arrangement.spacedBy(8.dp)) { buttons() }
                        }
                    }

                    TelemetryBar(readings, fresh = fresh, route = route, onClear = onClearDestination)
                }
            }
            if (navigating) {
                NavigationPanel(
                    search = live.search,
                    // As for a long press: only on the map the game runs, and while the PC is there to answer.
                    canAsk = live.link == LinkState.CONNECTED && marker != null,
                    onSearch = onSearch,
                    onPick = { place ->
                        navigating = false
                        onSetDestination(place.x, place.z, Display.placeLabel(place.name, place.city))
                    },
                    onFindStop = { kind ->
                        navigating = false
                        onFindStop(kind)
                    },
                    onDismiss = { navigating = false },
                )
            }
        }
    }
}

/** A banner that eases in under the status chip, and out again, when there is something to say. */
@Composable
private fun Banner(words: String?) {
    var last by remember { mutableStateOf(words) }
    if (words != null) last = words
    AnimatedVisibility(
        visible = words != null,
        enter = fadeIn(tween(200)) + expandVertically(tween(220)),
        exit = fadeOut(tween(140)) + shrinkVertically(tween(180)),
    ) {
        last?.let { NoticeBanner(it) }
    }
}

/** A button that pops in and out of the stack of buttons instead of appearing at once. */
@Composable
private fun Appear(visible: Boolean, content: @Composable () -> Unit) {
    AnimatedVisibility(
        visible = visible,
        enter = scaleIn(tween(180), initialScale = 0.6f) + fadeIn(tween(180)),
        exit = scaleOut(tween(140), targetScale = 0.6f) + fadeOut(tween(120)),
    ) { content() }
}

@Composable
private fun tripWarningWords(warning: TripWarning): String = stringResource(
    when (warning) {
        TripWarning.DEADLINE -> R.string.nav_warn_deadline
        TripWarning.SLEEP -> R.string.nav_warn_sleep
        TripWarning.FUEL -> R.string.nav_warn_fuel
    },
)

@Composable
private fun noticeWords(notice: MapNotice): String? = when (notice) {
    MapNotice.NONE -> null
    MapNotice.UNKNOWN_MAP -> stringResource(R.string.map_notice_unknown)
    MapNotice.UNKNOWN_MAP_WHILE_DRIVING -> stringResource(R.string.map_notice_unknown_game)
    MapNotice.MISMATCH -> stringResource(R.string.map_notice_mismatch)
    MapNotice.WAITING -> stringResource(R.string.map_notice_waiting)
    MapNotice.OUTSIDE -> stringResource(R.string.map_notice_outside)
}
