package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.HudMaxFontScale
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.ui.components.OverlayShape
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.ui.components.CompassGlyph
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.TelemetryBar
import com.akfaiz.cabpilot.ui.components.TurnCard
import com.akfaiz.cabpilot.ui.theme.MapOverlayTheme
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlin.math.roundToInt
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import com.akfaiz.cabpilot.connection.StopsAnswer
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import kotlinx.coroutines.launch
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
    onFindStops: suspend (StopKind) -> StopsAnswer,
    /** The city nearest to a place and its country, for the popup; null when the PC cannot say. */
    onWhereIs: suspend (Double, Double) -> Whereabouts?,
    onSearch: (query: String) -> Unit,
) {
    val manifest = pkg.manifest
    var following by rememberSaveable { mutableStateOf(true) }
    var headingUp by rememberSaveable(headingUpByDefault) { mutableStateOf(headingUpByDefault) }
    var problem by remember { mutableStateOf<UiText?>(null) }
    // Why the last look for a stop found nothing. It goes with the next thing looked at or searched for.
    var stopProblem by remember { mutableStateOf<UiText?>(null) }
    // Counts the compass presses that only turn the map back to north.
    var northRequest by remember { mutableIntStateOf(0) }
    // The camera's bearing, for the compass. Only the compass reads it, while drawing.
    var bearing by remember { mutableFloatStateOf(0f) }
    // A flat map turned by hand: the compass straightens it before it changes anything else.
    val turnedByHand by remember { derivedStateOf { !following && !headingUp && !Display.isNorth(bearing) } }

    // The place being looked at before leading to it: the pin, the popup over it, and the places a step away.
    var preview by remember { mutableStateOf<PlacePreview?>(null) }
    var focusTick by remember { mutableIntStateOf(0) }
    var pinOnScreen by remember { mutableStateOf<Offset?>(null) }
    var lookingUp by remember { mutableStateOf(false) }
    // How much of the bottom of the map the telemetry bar covers, so a place looked at is flown to above it.
    var barHeightPx by remember { mutableIntStateOf(0) }
    // On a narrow screen the cards along the top reach over the middle of the map: how far down they go.
    var topCardsPx by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    // The bar and the edge margin below it: what the truck and a place looked at are kept clear of.
    val bottomInsetPx = if (barHeightPx == 0) 0 else barHeightPx + with(density) { 24.dp.roundToPx() }
    val wideScreen = with(density) { LocalWindowInfo.current.containerSize.width.toDp() } >= 600.dp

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
    // While all is well a word is enough; anything else is said in full, with the game it is about.
    val healthy = statusColor == StatusColors.live
    val status = if (game == null || healthy) statusWords else stringResource(R.string.map_status_line, game, statusWords)

    // Looks at a place, and flies the camera there; one that is not on this map is not shown.
    val show: (PlacePreview?) -> Unit = { next ->
        val onMap = next == null || manifest.projection.toLonLat(next.current.x, next.current.z) != null
        if (onMap) {
            preview = next
            if (next != null) {
                stopProblem = null
                focusTick++
                following = false
            }
        }
    }
    // What the place is near, asked once for each place shown (a pressed point, a stop), while the PC is there.
    val shownPlace = preview?.current
    LaunchedEffect(shownPlace?.x, shownPlace?.z, live.link == LinkState.CONNECTED) {
        val item = shownPlace ?: return@LaunchedEffect
        if (item.near != null || item.subject is PreviewSubject.Named || live.link != LinkState.CONNECTED) return@LaunchedEffect
        val near = onWhereIs(item.x, item.z) ?: return@LaunchedEffect
        preview = preview?.withNear(item.x, item.z, near)
    }
    // Back puts the place down first, as the navigate panel (below, so it answers first) does for itself.
    BackHandler(enabled = preview != null) { preview = null }
    // The nearest stops of a kind, one at a time; a second press waits for the first answer.
    val lookUp: (StopKind) -> Unit = { kind ->
        if (!lookingUp) {
            lookingUp = true
            stopProblem = null
            scope.launch {
                when (val answer = onFindStops(kind)) {
                    is StopsAnswer.Found -> show(answer.preview)
                    is StopsAnswer.Problem -> stopProblem = answer.words
                }
                lookingUp = false
            }
        }
    }
    // While the panel stands over the right of the map, a place is flown to in the part still showing.
    val panelInsetPx = if (navigating && wideScreen) with(density) { (NavigationPanelWidth + 12.dp).roundToPx() } else 0
    val focus = preview?.current?.let { item ->
        manifest.projection.toLonLat(item.x, item.z)?.let { MapFocus(focusTick, it.lon, it.lat, panelInsetPx, bottomInsetPx) }
    }

    // What the panel standing beside the map leaves clear: the buttons and the telemetry bar keep out of its way.
    val clear = if (navigating && wideScreen) NavigationPanelWidth + 12.dp else 0.dp
    val panel: @Composable (Modifier) -> Unit = { panelModifier ->
        NavigationPanel(
            search = live.search,
            // As for a long press: only on the map the game runs, and while the PC is there to answer.
            canAsk = live.link == LinkState.CONNECTED && marker != null,
            busy = lookingUp,
            onSearch = { query ->
                stopProblem = null
                onSearch(query)
            },
            // What is picked is shown on the map, with the popup that leads there. A narrow screen has no room for
            // the panel beside it, so it gives way.
            onPick = { place ->
                if (!wideScreen) navigating = false
                show(PlacePreview.ofPlace(place))
            },
            onFindStop = { kind ->
                if (!wideScreen) navigating = false
                lookUp(kind)
            },
            onDismiss = { navigating = false },
            modifier = panelModifier,
        )
    }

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
            bottomInsetPx = bottomInsetPx,
            topInsetPx = if (wideScreen) 0 else topCardsPx,
            onLongPress = { lon, lat ->
                // Only on the map the game runs, and only while the PC is there to answer.
                if (live.link == LinkState.CONNECTED) {
                    manifest.destinationAt(live.snapshot, lon, lat)?.let { point ->
                        val truck = live.snapshot?.position
                        val away = truck?.let { Math.hypot(point.x - it.x, point.z - it.z).toFloat() }
                        show(PlacePreview.ofPoint(point.x, point.z, away))
                    }
                }
            },
            // A single place goes with a tap elsewhere; a list of places stays, so Previous and Next are not lost to a stray tap.
            onMapClick = { if ((preview?.items?.size ?: 0) <= 1) preview = null },
            focus = focus,
            onFocusScreen = { pinOnScreen = it },
        )

        // Nothing here but the cards and buttons takes a touch: the rest of the screen is the map's.
        MapOverlayTheme {
            BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
                val wide = maxWidth >= 600.dp
                Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    // The bar is measured first, so a large text size or a short screen takes room from the map and the
                    // cards above it, never from the bar's own lines.
                    Column(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    // Beside the buttons the card gets what is left of the row. Where that is too little for a distance in
                    // full at this text size (a narrow phone, or large text), the buttons take a row of their own above it.
                    val stackTop = !wide && this@BoxWithConstraints.maxWidth - 184.dp - 12.dp < 78.dp + 100.dp * minOf(density.fontScale, HudMaxFontScale)
                    val leftColumn: @Composable (Modifier) -> Unit = { leftModifier ->
                        val measured = leftModifier.onGloballyPositioned { topCardsPx = (it.positionInRoot().y + it.size.height).roundToInt() }
                        Column(measured, verticalArrangement = Arrangement.spacedBy(8.dp)) {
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
                                if (shownTurn != null && shownRoute != null) HudScale { TurnCard(shownTurn, shownRoute, fresh = fresh) }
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
                            Problem(stopProblem)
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
                                Button(onClick = { lookUp(kind) }, enabled = !lookingUp, shape = OverlayShape) { Text(words) }
                            }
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
                    val cluster: @Composable () -> Unit = {
                        if (wide) {
                            // The chip's words change length, so it goes first: the buttons stay where the thumb finds them.
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                StatusChip(status, statusColor, pulsing = pulsing, compact = healthy)
                                places()
                            }
                        } else {
                            Column(Modifier.widthIn(max = 200.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                StatusChip(status, statusColor, pulsing = pulsing, compact = healthy)
                                places()
                            }
                        }
                    }
                    val buttons: @Composable () -> Unit = {
                        // The buttons hang from the bottom: those that come and go are on top, so the compass never moves.
                        // Only after the map was moved by hand; a press goes back to the truck.
                        Appear(visible = marker != null && !following) {
                            OverlayButton(stringResource(R.string.map_action_recenter), { following = true }) { tint -> RecenterGlyph(tint) }
                        }
                        Appear(visible = route != null) {
                            OverlayButton(
                                description = stringResource(if (voiceOn) R.string.nav_voice_off else R.string.nav_voice_on),
                                onClick = { voiceOn = !voiceOn },
                                emphasized = voiceOn,
                            ) { tint -> VoiceGlyph(voiceOn, tint) }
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
                    }
                    val sideButtons: @Composable (Modifier) -> Unit = { sideModifier ->
                        BoxWithConstraints(sideModifier) {
                            // A short screen has no room for a column of buttons above the bar.
                            if (maxHeight >= ButtonColumnHeight) {
                                Column(Modifier.align(Alignment.BottomEnd).padding(end = clear).overflowUp(), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.End) { buttons() }
                            } else {
                                Row(Modifier.align(Alignment.BottomEnd).padding(end = clear).overflowUp(), horizontalArrangement = Arrangement.spacedBy(8.dp)) { buttons() }
                            }
                        }
                    }
                    if (stackTop) {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopEnd) { cluster() }
                            leftColumn(Modifier.fillMaxWidth())
                        }
                        sideButtons(Modifier.weight(1f).fillMaxWidth())
                    } else {
                        Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            leftColumn(Modifier.weight(1f))
                            Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.End) {
                                cluster()
                                sideButtons(Modifier.weight(1f))
                            }
                        }
                    }

                    }

                    HudScale {
                        TelemetryBar(readings, fresh = fresh, route = route, onClear = onClearDestination, canClear = live.link == LinkState.CONNECTED, modifier = Modifier.padding(end = clear).onSizeChanged { barHeightPx = it.height })
                    }
                }
            }
            val shown = preview
            if (shown != null && focus != null) {
                // A stop has no name of its own: it is led to by what it is, not as "Chosen point".
                val stopLabel = (shown.current.subject as? PreviewSubject.Stop)?.let { stringResource(stopName(it.kind)) }
                PlacePopup(
                    preview = shown,
                    anchor = { pinOnScreen },
                    canNavigate = live.link == LinkState.CONNECTED && marker != null,
                    onPrevious = { show(shown.previous()) },
                    onNext = { show(shown.next()) },
                    onNavigate = {
                        val item = shown.current
                        preview = null
                        navigating = false
                        following = true
                        onSetDestination(item.x, item.z, item.label ?: stopLabel)
                    },
                    onClose = { preview = null },
                )
            }
            // A wide screen has room beside the map, under the buttons along the top; a narrow one has none, and the
            // panel covers it.
            Box(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
                AnimatedVisibility(
                    visible = navigating,
                    modifier = if (wideScreen) Modifier.align(Alignment.TopEnd).padding(top = 68.dp) else Modifier.align(Alignment.CenterEnd),
                    enter = slideInHorizontally(tween(240)) { it } + fadeIn(tween(200)),
                    exit = slideOutHorizontally(tween(180)) { it } + fadeOut(tween(140)),
                ) { panel(if (wideScreen) Modifier.width(NavigationPanelWidth) else Modifier.fillMaxWidth()) }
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

/** Recenter, voice and compass, one above the other. */
private val ButtonColumnHeight = 184.dp

/** A button that pops in and out of the stack of buttons instead of appearing at once. */
/**
 * Rests the bottom of the content on the bottom of the room it is given, and lets it rise out of the top when the room is
 * shorter than it is, so a button group is never half under the bar below.
 */
private fun Modifier.overflowUp(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(minHeight = 0, maxHeight = Constraints.Infinity))
    val height = if (constraints.hasBoundedHeight) minOf(constraints.maxHeight, placeable.height) else placeable.height
    layout(placeable.width, height) { placeable.place(0, height - placeable.height) }
}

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
