package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.connection.StopsAnswer
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.MAX_VIAS
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.EventNotices
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewItem
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import com.akfaiz.cabpilot.core.presentation.RangeRing
import com.akfaiz.cabpilot.core.presentation.RangeRings
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.destinationAt
import com.akfaiz.cabpilot.core.presentation.lineOnMap
import com.akfaiz.cabpilot.core.presentation.noticeFor
import com.akfaiz.cabpilot.core.presentation.routeOnMap
import com.akfaiz.cabpilot.ui.components.LandscapeOnly
import com.akfaiz.cabpilot.ui.components.LocalOverlayLook
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.OverlayLook
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.distanceWords
import com.akfaiz.cabpilot.ui.components.lastLive
import com.akfaiz.cabpilot.ui.components.overlayLook
import com.akfaiz.cabpilot.ui.components.rememberLeatherPanel
import com.akfaiz.cabpilot.ui.speech.Voice
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.DashboardTheme
import com.akfaiz.cabpilot.ui.theme.MapOverlayTheme
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/**
 * The map, full screen, with the controls floating over it as in a navigation app: the state at the top, the
 * buttons at the side, the dials and the arrival in the corners at the bottom. The marker obeys the same identity and freshness rules as ever
 * (`VectorManifest.liveMarker`); the banner under the state says why a truck is hidden.
 */
@Composable
fun MapScreen(
    pkg: VectorPackage,
    live: LiveState,
    /** What is to be said against the map, if anything. */
    update: MapUpdate?,
    headingUpByDefault: Boolean,
    showSecretRoads: Boolean,
    showTrafficLights: Boolean,
    showSpeedCameras: Boolean,
    mapType: MapType,
    /** How large the map is while it follows the truck, in percent. */
    mapZoom: Int,
    layout: MapLayout,
    shownWidgets: Set<TelemetryWidget>,
    screenMode: ScreenMode,
    dashboardStyle: DashboardStyle,
    units: UnitsChoice,
    onMaps: () -> Unit,
    onSettings: () -> Unit,
    onSetDestination: (x: Double, z: Double, label: String?) -> Unit,
    onClearDestination: () -> Unit,
    /** Stop at a place before the destination. */
    onAddStop: (x: Double, z: Double, label: String?, kind: StopKind?) -> Unit,
    onRemoveStop: (id: Long) -> Unit,
    onFindStops: suspend (StopKind) -> StopsAnswer,
    /** The city nearest to a place and its country, for the popup; null when the PC cannot say. */
    onWhereIs: suspend (Double, Double) -> Whereabouts?,
    /** How far a place is from the truck by road and by ferry, for the popup; null when the PC cannot say. */
    onWayTo: suspend (Double, Double) -> Way?,
    onSearch: (query: String) -> Unit,
    /** The buttons of the game on the panel, in this order. */
    buttonBox: List<BoxButton>,
    onButtonBox: (List<BoxButton>) -> Unit,
    /** A finger is put on a button of the game, or lifted from it. */
    onButton: (BoxButton, down: Boolean) -> Unit,
    voice: VoiceSettings,
    onVoice: (VoiceSettings) -> Unit,
) {
    val manifest = pkg.manifest
    val state = rememberMapScreenState(headingUpByDefault)
    val places = remember { HudPlaces() }
    val scope = rememberCoroutineScope()
    val dashboard = screenMode == ScreenMode.DASHBOARD
    LandscapeOnly(dashboard)
    val room = MapRoom(LocalDensity.current, LocalWindowInfo.current.containerSize, dashboard, layout == MapLayout.MINIMALIST && !dashboard, state.side, places)

    // The units of the game that is running, or before it says, of the game the open map is of.
    val played = live.snapshot?.game?.takeIf { it != GameKind.UNKNOWN }
        ?: GameKind.entries.firstOrNull { it.wire == manifest.game } ?: GameKind.UNKNOWN
    val unitSystem = units.unitsFor(played)
    val drive = driveOn(manifest, live, Readings.of(live.snapshot, unitSystem, shownWidgets), showTrafficLights)
    Voice(if (drive.fresh && drive.turn != null) live.cues else emptyList(), voice, unitSystem)

    val lookUp: (StopKind) -> Unit = { state.lookUp(it, manifest, scope, onFindStops) }
    val hud = Hud(
        state, drive, drive.route?.let { lastLive(it, drive.fresh) }, room, places, voice.on,
        HudActions(onMaps, onSettings, onClearDestination, onRemoveStop, lookUp, open = { state.open(it, room) }, onVoiceOn = { onVoice(voice.copy(on = it)) }),
        // Without the PC there is nothing to be done about it.
        update.takeIf { drive.connected },
    )
    MoreOfPlace(state, drive.connected, onWhereIs, onWayTo)
    RecenterUnderWay(state, underWay = drive.fresh && drive.marker != null && Display.isUnderWay(drive.snapshot?.gameStatus, drive.vehicle?.speedMps))
    // Back puts the place down first, as the navigate panel (below, so it answers first) does for itself.
    BackHandler(enabled = state.preview != null) { state.putDown(dashboard) }
    BackHandler(enabled = state.detail != null) { state.detail = null }
    val over = state.detail.isOver(drive)
    LaunchedEffect(over) { if (over) state.detail = null }

    // Only on the way somewhere is there a place to stop before.
    val canAddStop = drive.route != null && !drive.route.arrived
    val focus = state.preview?.let { preview ->
        manifest.projection.toLonLat(preview.current.x, preview.current.z)?.let { room.focus(state.focusTick, it, stepper = canAddStop && preview.items.size > 1) }
    }
    // The card that tells of the place on the dashboard is as tall as what it has to say, which may come later: the pin is then moved clear of it.
    LaunchedEffect(dashboard, places.mapCover) { if (dashboard) state.placeAgain() }
    // The panel coming or going moves what the place is told in, under the panel or over the pin: the pin makes room for it.
    LaunchedEffect(room.besidePanel) { state.placeAgain() }
    val choice = placeChoice(hud, manifest, canAddStop, onSetDestination, onAddStop, onSearch)
    val panels = SidePanels(
        search = { panelModifier -> SearchPanel(hud, manifest, onSearch, panelModifier, narrow = dashboard) },
        buttons = { panelModifier -> ButtonBoxPanel(buttonBox, live, onButton, onButtonBox, onDismiss = { state.side = null }, panelModifier) },
    )
    // The panel keeps what it shows while it leaves.
    var sideShown by remember { mutableStateOf(SidePanel.SEARCH) }
    if (room.sideOpen) state.side?.let { sideShown = it }

    val style = dashboardStyle.takeIf { dashboard }
    val leather = if (style == DashboardStyle.RETRO) rememberLeatherPanel(room.screen.height) else null
    val wholePanel = remember(leather) { leather?.invoke(Offset.Zero) }
    DashboardTheme(style, unitSystem) {
        Box(Modifier.fillMaxSize().watchTouches(state).background(Cab.colors.page).then(if (wholePanel != null) Modifier.background(wholePanel) else Modifier)) {
            // How close the camera follows goes by km/h whatever is shown.
            val followZoom = Display.followZoom(drive.vehicle?.speedMps?.let { Display.speedKmh(it) }, drive.turn?.distanceM?.toDouble(), mapZoom)
            VectorMapView(
                pkg = pkg,
                marker = drive.marker,
                following = state.following,
                onFollowingChange = { state.following = it },
                headingUp = state.headingUp,
                northRequest = state.northRequest,
                onProblem = { state.problem = it },
                modifier = room.slot?.let { Modifier.within(it) } ?: Modifier.fillMaxSize(),
                route = drive.route?.drawn,
                look = mapLook(style),
                onBearingChange = { state.bearing = it },
                showSecretRoads = showSecretRoads,
                showTrafficLights = showTrafficLights,
                showSpeedCameras = showSpeedCameras,
                mapType = mapType,
                followZoom = followZoom,
                rings = if (style == DashboardStyle.COCKPIT) RangeRings.radii(followZoom, unitSystem).map { RangeRing(it, distanceWords(it.toFloat())) } else emptyList(),
                bottomInsetPx = room.truckBottomInset,
                topInsetPx = room.truckTopInset,
                rightInsetPx = room.panelInset,
                leftInsetPx = room.truckLeftInset,
                onLongPress = { lon, lat ->
                    // Only on the map the game runs, and only while the PC is there to answer.
                    if (drive.connected) {
                        manifest.destinationAt(live.snapshot, lon, lat)?.let { state.show(PlacePreview.ofPoint(it.x, it.z), manifest) }
                    }
                },
                // A single place goes with a tap elsewhere; a list of places stays, so Previous and Next are not lost to a stray tap.
                onMapClick = {
                    state.detail = null
                    if ((state.preview?.items?.size ?: 0) <= 1) state.putDown(dashboard)
                },
                focus = focus,
                onFocusScreen = { state.pinOnScreen = it },
            )

            // Nothing here but the cards and buttons takes a touch: the rest of the screen is the map's.
            MapOverlay(room.small, overlayLook(layout, style)) {
                // The keyboard comes up over the cards at the bottom, it does not push them up the map.
                Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout)).padding(room.margin)) {
                    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                        val fit = HudFit(maxWidth, maxHeight, room)
                        if (style != null) DashboardHud(hud, fit, style, leather, choice, search = { panels.Show(sideShown, Modifier.fillMaxWidth()) })
                        else MapHud(hud, fit, layout)
                    }
                    PanelBelow(room, panels)
                }
                val shown = state.preview.takeIf { focus != null && !dashboard }
                if (shown != null && !room.besidePanel) PlacePopup(shown, choice, { state.pinOnScreen }, clear = room.popupClear)
                state.detail?.let { MapDetails(hud, it) }
                if (!dashboard) PanelAtSide(room, panels, sideShown, shown, choice)
            }
        }
    }
}

/** What there is to show of the drive on this map. */
@Composable
private fun driveOn(manifest: VectorManifest, live: LiveState, readings: Readings, showTrafficLights: Boolean): Drive {
    val fresh = live.isFresh
    val snapshot = live.snapshot
    val marker = manifest.liveMarker(snapshot, fresh)
    // Many snapshots come for one route: its line is made, and given to the map, only when the PC sends another route.
    val routeLine = remember(manifest, live.route) { manifest.lineOnMap(live.route) }
    val route = manifest.routeOnMap(snapshot, live.route, fresh, routeLine)
    // They are about the way that is drawn, and what they rest on is old once the PC is quiet.
    val warnings = snapshot?.warnings?.takeIf { fresh && route != null }.orEmpty()
    val (statusWords, statusColor) = statusLabel(live)
    val game = snapshot?.game?.takeIf { it != GameKind.UNKNOWN }?.wire?.uppercase()
    return Drive(
        live = live,
        marker = marker,
        notice = manifest.noticeFor(snapshot, fresh, marker),
        route = route,
        routeStatus = if (manifest.matchesMap(snapshot)) live.route?.status else null,
        turn = nextTurn(live, route),
        readings = readings.warnedOf(warnings),
        news = newsOf(live),
        // While all is well a word is enough; anything else is said in full, with the game it is about.
        status = if (game == null || statusColor == StatusColors.live) statusWords else stringResource(R.string.map_status_line, game, statusWords),
        showTrafficLights = showTrafficLights,
    )
}

/**
 * What to do next on the [route] that is drawn: only on the map the game runs, and only of the route the PC sent last.
 * While the PC is quiet the last one stays, as old as the rest of the figures.
 */
@Composable
private fun nextTurn(live: LiveState, route: RouteOnMap?): Guidance? {
    var last by remember { mutableStateOf(live.snapshot?.guidance) }
    if (live.isFresh) last = live.snapshot?.guidance
    return last?.takeIf { route != null && it.revision == live.route?.revision }
}

/** What has just happened, for a while: only what the PC tells of while it is being listened to. */
@Composable
private fun newsOf(live: LiveState): List<GameEvent> {
    val notices = remember { EventNotices() }
    var news by remember { mutableStateOf(emptyList<GameEvent>()) }
    val session = live.snapshot?.sessionId?.takeIf { live.link == LinkState.CONNECTED }
    val events = live.snapshot?.events.orEmpty()
    LaunchedEffect(session, events) {
        val happened = notices.see(session, events)
        if (happened.isNotEmpty()) news = happened
    }
    LaunchedEffect(news) {
        if (news.isNotEmpty()) {
            delay(NEWS_MS)
            news = emptyList()
        }
    }
    return news
}

/** Asks the PC, once for each place looked at and while it is there, what did not come with the place: what it is near, and how far it is. */
@Composable
private fun MoreOfPlace(state: MapScreenState, connected: Boolean, onWhereIs: suspend (Double, Double) -> Whereabouts?, onWayTo: suspend (Double, Double) -> Way?) {
    val place = state.preview?.current
    LaunchedEffect(place?.x, place?.z, connected) {
        if (place == null || place.near != null || place.subject is PreviewSubject.Named || !connected) return@LaunchedEffect
        val near = onWhereIs(place.x, place.z) ?: return@LaunchedEffect
        state.tell { it.withNear(place.x, place.z, near) }
    }
    LaunchedEffect(place?.x, place?.z, connected) {
        if (place == null || place.way != null || !connected) return@LaunchedEffect
        val way = onWayTo(place.x, place.z) ?: return@LaunchedEffect
        state.tell { it.withWay(place.x, place.z, way) }
    }
}

/** A map left where a finger moved it goes back to the truck that is [underWay]. Not while a place is looked at: that stays until it is put down. */
@Composable
private fun RecenterUnderWay(state: MapScreenState, underWay: Boolean) {
    val due = underWay && !state.following && !state.touching && state.preview == null
    LaunchedEffect(due, state.touches) {
        if (due) {
            delay(Display.RECENTER_AFTER_MS)
            state.following = true
        }
    }
}

/** Tells the [state] of every touch, on the map and on what floats over it, and takes none of them. */
private fun Modifier.watchTouches(state: MapScreenState): Modifier = pointerInput(state) {
    awaitPointerEventScope {
        while (true) state.touch(down = awaitPointerEvent(PointerEventPass.Initial).changes.any { it.pressed })
    }
}

/** What can be done with the place looked at. */
@Composable
private fun placeChoice(
    hud: Hud,
    manifest: VectorManifest,
    canAddStop: Boolean,
    onSetDestination: (x: Double, z: Double, label: String?) -> Unit,
    onAddStop: (x: Double, z: Double, label: String?, kind: StopKind?) -> Unit,
    onSearch: (query: String) -> Unit,
): PlaceChoice {
    val state = hud.state
    val route = hud.drive.route
    // A stop has no name of its own: it is led to by what it is, not as "Chosen point".
    val stopLabel = (state.preview?.current?.subject as? PreviewSubject.Stop)?.let { stringResource(stopName(it.kind)) }
    fun choose(then: (PreviewItem) -> Unit) {
        val item = state.preview?.current ?: return
        state.chosen()
        // Found and chosen: the next look for a place starts afresh.
        onSearch("")
        then(item)
    }
    return PlaceChoice(
        canNavigate = hud.drive.canAsk,
        onNavigate = { choose { onSetDestination(it.x, it.z, it.label ?: stopLabel) } },
        onAddStop = { choose { onAddStop(it.x, it.z, it.label ?: stopLabel, (it.subject as? PreviewSubject.Stop)?.kind) } }.takeIf { canAddStop },
        stopsFull = route?.stops.orEmpty().size >= MAX_VIAS,
        stopFirst = route?.source == DestinationSource.JOB,
        onPrevious = { state.show(state.preview?.previous(), manifest) },
        onNext = { state.show(state.preview?.next(), manifest) },
        onClose = { state.putDown(hud.room.dashboard) },
    )
}

/** The colors and the [look] of what floats over the map, and whether it is drawn [small]. */
@Composable
internal fun MapOverlay(small: Boolean, look: OverlayLook, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalSmallOverlay provides small, LocalOverlayLook provides look) { MapOverlayTheme(black = look == OverlayLook.CLASSIC, content) }
}

/** At this place on the screen, and as large. */
@Composable
private fun Modifier.within(slot: Rect): Modifier = with(LocalDensity.current) {
    this@within.offset { IntOffset(slot.left.roundToInt(), slot.top.roundToInt()) }.size(slot.width.toDp(), slot.height.toDp())
}

/** How long something that happened is said. */
internal const val NEWS_MS = 8_000L
