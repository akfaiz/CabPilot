package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.connection.StopsAnswer
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.presentation.roadLength
import com.akfaiz.cabpilot.core.presentation.speed
import com.akfaiz.cabpilot.core.presentation.volume
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.MAX_VIAS
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceSession
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.EventNotices
import com.akfaiz.cabpilot.core.presentation.FuelExtras
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.presentation.MapRecolor
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import com.akfaiz.cabpilot.core.presentation.Signals
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.presentation.destinationAt
import com.akfaiz.cabpilot.core.presentation.noticeFor
import com.akfaiz.cabpilot.core.presentation.routeOnMap
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.Aluminium
import com.akfaiz.cabpilot.ui.components.ButtonBoxGlyph
import com.akfaiz.cabpilot.ui.components.CompassGlyph
import com.akfaiz.cabpilot.ui.components.FuelGlyph
import com.akfaiz.cabpilot.ui.components.GameClock
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.HudMaxFontScale
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.InstrumentRow
import com.akfaiz.cabpilot.ui.components.LampBar
import com.akfaiz.cabpilot.ui.components.LocalPanelStyle
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.MapsGlyph
import com.akfaiz.cabpilot.ui.components.ModernEngine
import com.akfaiz.cabpilot.ui.components.ModernSpeed
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.OverlayButton
import com.akfaiz.cabpilot.ui.components.OverlayButtonSize
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RecenterGlyph
import com.akfaiz.cabpilot.ui.components.RestGlyph
import com.akfaiz.cabpilot.ui.components.RestPills
import com.akfaiz.cabpilot.ui.components.RestTimes
import com.akfaiz.cabpilot.ui.components.RetroEngine
import com.akfaiz.cabpilot.ui.components.RetroSpeed
import com.akfaiz.cabpilot.ui.components.RetroTripDisplay
import com.akfaiz.cabpilot.ui.components.SearchGlyph
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonBleed
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonSize
import com.akfaiz.cabpilot.ui.components.StatusChip
import com.akfaiz.cabpilot.ui.components.TrafficLightPill
import com.akfaiz.cabpilot.ui.components.TruckCard
import com.akfaiz.cabpilot.ui.components.TruckPills
import com.akfaiz.cabpilot.ui.components.TurnCard
import com.akfaiz.cabpilot.ui.components.TurnStrip
import com.akfaiz.cabpilot.ui.components.VoiceGlyph
import com.akfaiz.cabpilot.ui.components.instrumentRoom
import com.akfaiz.cabpilot.ui.components.rememberLeatherPanel
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.ui.settings.ButtonBoxDialog
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.DashboardTheme
import com.akfaiz.cabpilot.ui.theme.MapOverlayTheme
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The map, full screen, with the controls floating over it as in a navigation app: the state at the top, the
 * buttons at the side, the dials and the arrival in the corners at the bottom. The marker obeys the same identity and freshness rules as ever
 * (`VectorManifest.liveMarker`); the banner under the state says why a truck is hidden.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MapScreen(
    pkg: VectorPackage,
    live: LiveState,
    headingUpByDefault: Boolean,
    showSecretRoads: Boolean,
    showTrafficLights: Boolean,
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
    // The reading or time left that was pressed, while its details are open.
    var detail by rememberSaveable { mutableStateOf<MapDetail?>(null) }
    // Where the dashboard has its map, on the screen, and how much of it the cards along its top and bottom cover.
    var dashboardBottomPx by remember { mutableIntStateOf(0) }
    var mapSlot by remember { mutableStateOf<Rect?>(null) }
    var mapCover by remember { mutableStateOf(MapCover()) }
    // Where the dials and the arrival are: how far up the map they reach, and how much of its middle they leave.
    var gaugesTopPx by remember { mutableIntStateOf(Int.MAX_VALUE) }
    var cardsTopPx by remember { mutableIntStateOf(Int.MAX_VALUE) }
    var gaugesRightPx by remember { mutableIntStateOf(0) }
    var cardsLeftPx by remember { mutableIntStateOf(Int.MAX_VALUE) }
    var cardsRightPx by remember { mutableIntStateOf(0) }
    // Where the middle is not free, the cards along the top may reach over the truck too: how far down they go.
    var topCardsPx by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val screen = LocalWindowInfo.current.containerSize
    val wideScreen = with(density) { screen.width.toDp() } >= WideWidth
    // The panel stands beside the map only where the dials and the arrival still fit next to it.
    val screenHeight = with(density) { screen.height.toDp() }
    val screenWidth = with(density) { screen.width.toDp() }
    val panelBeside = with(density) { screen.width.toDp() } >= PanelBesideWidth
    val dashboard = screenMode == ScreenMode.DASHBOARD
    // On the dashboard it stands beside the map wherever that is between the gauges. Where it lies over the map it gives way to
    // what is picked in it.
    val panelStays = if (dashboard) screen.width > screen.height else panelBeside
    // What a place looked at is kept clear of: the dials and the arrival, whole.
    val hudTopPx = minOf(gaugesTopPx, cardsTopPx)
    val bottomInsetPx = if (hudTopPx == Int.MAX_VALUE) 0 else screen.height - hudTopPx + with(density) { EdgeMargin.roundToPx() }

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
    // Of the two panels one is open at a time.
    var side by rememberSaveable { mutableStateOf<SidePanel?>(null) }
    var choosingButtons by rememberSaveable { mutableStateOf(false) }
    val navigating = side == SidePanel.SEARCH
    // On an upright screen the buttons stand under everything else, by the thumbs, and the rest gives them the height.
    val boxBelow = screen.height >= screen.width
    val sideOpen = navigating || (side == SidePanel.BUTTONS && !boxBelow)
    // The panel keeps what it shows while it leaves.
    var sideShown by remember { mutableStateOf(SidePanel.SEARCH) }
    if (sideOpen) side?.let { sideShown = it }
    var voiceOn by rememberSaveable { mutableStateOf(false) }
    // The units of the game that is running, or before it says, of the game the open map is of.
    val played = live.snapshot?.game?.takeIf { it != GameKind.UNKNOWN }
        ?: GameKind.entries.firstOrNull { it.wire == manifest.game } ?: GameKind.UNKNOWN
    val unitSystem = units.unitsFor(played)
    Voice(turn?.spoken, voiceOn, unitSystem)
    // A route that cannot be drawn says why, when the game does run this map.
    val routeNotice = if (manifest.matchesMap(live.snapshot)) live.route?.status else null

    val vehicle = live.snapshot?.vehicle
    // How close the camera follows goes by km/h whatever is shown.
    val speedKmh = vehicle?.speedMps?.let { Display.speedKmh(it) }
    val electric = vehicle?.electric == true
    // A battery is in kWh in either system.
    val shownVolume = { liters: Float -> liters.roundToInt().let { if (electric) it else Display.volume(it, unitSystem) } }
    val readings = Readings(
        speed = vehicle?.speedMps?.let { Display.speed(it, unitSystem) },
        limit = live.snapshot?.navigation?.speedLimitMps?.takeIf { it > 0f }?.let { Display.speed(it, unitSystem) },
        rpm = Display.engineRpm(vehicle?.engineRpm),
        gear = Display.gearLabel(vehicle?.gear).let { if ((vehicle?.gear ?: 0) > 0) "D$it" else it },
        fuelPercent = Display.fuelPercent(vehicle?.fuelLiters, vehicle?.fuelCapacityLiters),
        fuel = vehicle?.fuelLiters?.let(shownVolume),
        fuelCapacity = vehicle?.fuelCapacityLiters?.takeIf { it > 0f }?.let(shownVolume),
        fuelRange = vehicle?.fuelRangeKm?.takeIf { it > 0f }?.let { Display.roadLength(it.roundToInt(), unitSystem) },
        lowFuel = vehicle?.fuelWarning == true,
        electric = electric,
        sleepMinutes = vehicle?.restStopMinutes,
        breakMinutes = vehicle?.mandatoryBreakMinutes,
        cruise = vehicle?.cruiseControlMps?.let { Display.speed(it, unitSystem) }?.takeIf { it > 0 },
        odometer = vehicle?.odometerKm?.takeIf { it.isFinite() && it >= 0f }?.let { Display.roadLength(it.toInt(), unitSystem) },
        lamps = Lamp.lit(vehicle),
        damage = DamageFigures.of(live.snapshot?.damage),
        job = JobFigures.of(live.snapshot?.job, live.snapshot?.gameTimeMinutes, live.snapshot?.passengerSatisfaction),
        signals = Signals.of(vehicle),
        instruments = Instrument.of(vehicle, unitSystem),
        lampPlaces = Lamp.onDashboard(vehicle),
        shown = shownWidgets,
    )
    val gameKind = live.snapshot?.game ?: GameKind.UNKNOWN
    // What has just happened, said for a while: only what the PC tells of while it is being listened to.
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
                detail = null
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
    // How far it is, for a place that did not come with it: a pressed point.
    LaunchedEffect(shownPlace?.x, shownPlace?.z, live.link == LinkState.CONNECTED) {
        val item = shownPlace ?: return@LaunchedEffect
        if (item.way != null || live.link != LinkState.CONNECTED) return@LaunchedEffect
        val way = onWayTo(item.x, item.z) ?: return@LaunchedEffect
        preview = preview?.withWay(item.x, item.z, way)
    }
    // Back puts the place down first, as the navigate panel (below, so it answers first) does for itself.
    val putDown = {
        // The dashboard's map is there for the truck, so it goes back to it.
        if (dashboard && preview != null) following = true
        preview = null
    }
    BackHandler(enabled = preview != null) { putDown() }
    BackHandler(enabled = detail != null) { detail = null }
    // A second press on the same thing closes what the first opened.
    val open: (MapDetail) -> Unit = {
        detail = it.takeIf { pressed -> pressed != detail }
        // The dashboard's map has room for one card over it.
        if (dashboard) {
            putDown()
            if (!panelStays && navigating) side = null
        }
    }
    val openRest: (RestTimes) -> Unit = { open(MapDetail.of(it)) }
    val openFuel: () -> Unit = { open(MapDetail.FUEL) }
    val openStops: () -> Unit = { open(MapDetail.STOPS) }
    val openTruck: (TruckCard) -> Unit = {
        open(
            when (it) {
                TruckCard.WARNINGS -> MapDetail.WARNINGS
                TruckCard.DAMAGE -> MapDetail.DAMAGE
                TruckCard.JOB -> MapDetail.JOB
            },
        )
    }
    // A card about something that is over closes: the last lamp out, the truck repaired, the job done, the stops made.
    val over = when (detail) {
        MapDetail.WARNINGS -> !readings.showsLamps
        MapDetail.DAMAGE -> !readings.showsDamage
        MapDetail.JOB -> !readings.showsJob
        MapDetail.STOPS -> route != null && route.nextStop == null
        else -> false
    }
    LaunchedEffect(over) { if (over) detail = null }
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
    // On a screen too narrow for both, the buttons lie over the right half of the map, and the truck keeps the left.
    val buttonsOver = side == SidePanel.BUTTONS && sideOpen && !panelBeside && !dashboard
    val buttonsOverWidth = minOf(NavigationPanelWidth, screenWidth / 2)
    // While the panel stands over the right of the map, a place is flown to in the part still showing.
    val panelInsetPx = with(density) {
        when {
            buttonsOver -> (buttonsOverWidth + 12.dp).roundToPx()
            sideOpen && panelBeside && !dashboard -> (NavigationPanelWidth + 12.dp).roundToPx()
            else -> 0
        }
    }

    // The minimalist layout draws everything that floats small, further from the edges of a wide screen.
    val minimal = layout == MapLayout.MINIMALIST && !dashboard
    val buttonSize = if (minimal) SmallOverlayButtonSize else OverlayButtonSize
    val buttonGap = if (minimal) 0.dp else ButtonGap
    // Three buttons in a column, as down the side. What stands at the top of a narrow screen is no wider than that either.
    val buttonRun = buttonSize * 3 + buttonGap * 2
    // A small button's face is set in from its touch area: it is moved out by as much, to line up with the cards.
    val bleed = if (minimal) SmallOverlayButtonBleed else 0.dp
    val margin = if (minimal && wideScreen) MinimalEdgeMargin else EdgeMargin

    // What the panel standing beside the map leaves clear: the buttons, the dials and the arrival keep out of its way.
    val besidePanel = sideOpen && panelBeside && !dashboard
    val clear = if (besidePanel) NavigationPanelWidth + 12.dp else 0.dp
    // The truck drives down the middle of the map: where nothing stands there, it may sit as low as the dials.
    val truckHalf = with(density) { 40.dp.roundToPx() }
    val middle = (screen.width - panelInsetPx) / 2
    val middleIsFree = wideScreen && gaugesRightPx + truckHalf < middle && cardsLeftPx - truckHalf > middle
    // A place looked at stands above the dials and the arrival. Where that leaves too little for the popup over it, and
    // nothing stands in the middle, it comes down between them. Elsewhere it comes down as far as what stands under it allows,
    // for the popup to stand under the turn and not over it.
    // Only on the way somewhere is there a place to stop before.
    val canAddStop = route != null && !route.arrived
    val stepperRow = if (canAddStop && (preview?.items?.size ?: 0) > 1) PopupStepperRow else 0.dp
    val popupPx = with(density) { (PopupTopRoom + stepperRow + PopupTextRoom * density.fontScale).roundToPx() }
    val underPinPx = minOf(if (wideScreen && cardsLeftPx - truckHalf > middle) gaugesTopPx else hudTopPx, screen.height)
    val pinUnderPx = with(density) { PinRoom.roundToPx() }
    val pinRoomPx = with(density) { DashboardPinRoom.roundToPx() }
    val popupRoomPx = if (middleIsFree) popupPx else minOf(topCardsPx + popupPx, underPinPx - pinUnderPx).coerceAtLeast(0)
    // On a narrow screen the popup leaves the buttons down the side their column too, where it is still wide enough without it.
    val sideColumn = EdgeMargin + buttonSize - bleed
    val popupClear = if (!wideScreen && with(density) { screen.width.toDp() } - sideColumn >= PopupLeastWidth) sideColumn else 0.dp
    val focus = preview?.current?.let { item ->
        manifest.projection.toLonLat(item.x, item.z)?.let {
            // On the dashboard between the turn and the card that tells of the place.
            if (dashboard) MapFocus(focusTick, it.lon, it.lat, bottomInsetPx = mapCover.bottom, highestPx = mapCover.top + pinRoomPx)
            // Told of in the panel's column, it has no popup over it: it only stands clear of the turn.
            else if (besidePanel) MapFocus(focusTick, it.lon, it.lat, panelInsetPx, bottomInsetPx, minOf(topCardsPx + pinRoomPx, underPinPx - pinUnderPx).coerceAtLeast(0))
            else MapFocus(focusTick, it.lon, it.lat, panelInsetPx, bottomInsetPx, popupRoomPx)
        }
    }
    // That card is as tall as what it has to say, which may come later: the pin is then moved clear of it.
    LaunchedEffect(dashboard, mapCover.bottom) { if (dashboard && preview != null) focusTick++ }
    // The panel coming or going moves what the place is told in, under the panel or over the pin: the pin makes room for it.
    LaunchedEffect(besidePanel) { if (preview != null) focusTick++ }
    val panel: @Composable (Modifier, Boolean) -> Unit = { panelModifier, narrow ->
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
                if (!panelStays) side = null
                show(PlacePreview.ofPlace(place))
            },
            onFindStop = { kind ->
                if (!panelStays) side = null
                lookUp(kind)
            },
            // The pin of a result goes with the results.
            onClear = {
                onSearch("")
                if (preview?.current?.subject is PreviewSubject.Named) putDown()
            },
            onDismiss = { side = null },
            modifier = panelModifier,
            narrow = narrow,
        )
    }
    val buttonPanel: @Composable (Modifier) -> Unit = { panelModifier ->
        ButtonBoxPanel(buttonBox, live, onButton, onEdit = { choosingButtons = true }, onDismiss = { side = null }, panelModifier)
    }
    val sidePanel: @Composable (Modifier, Boolean) -> Unit = { panelModifier, narrow ->
        if (sideShown == SidePanel.BUTTONS) buttonPanel(panelModifier) else panel(panelModifier, narrow)
    }

    // What can be done with the place looked at.
    val canNavigate = live.link == LinkState.CONNECTED && marker != null
    val stopsFull = route?.stops.orEmpty().size >= MAX_VIAS
    val stopFirst = route?.source == DestinationSource.JOB
    // A stop has no name of its own: it is led to by what it is, not as "Chosen point".
    val stopLabel = (preview?.current?.subject as? PreviewSubject.Stop)?.let { stringResource(stopName(it.kind)) }
    val toPrevious = { show(preview?.previous()) }
    val toNext = { show(preview?.next()) }
    val chosen: () -> Unit = {
        preview = null
        if (navigating) side = null
        following = true
        // Found and chosen: the next look for a place starts afresh.
        onSearch("")
    }
    val lead: () -> Unit = {
        preview?.current?.let { item ->
            chosen()
            onSetDestination(item.x, item.z, item.label ?: stopLabel)
        }
    }
    val stopThere: (() -> Unit)? = {
        preview?.current?.let { item ->
            chosen()
            onAddStop(item.x, item.z, item.label ?: stopLabel, (item.subject as? PreviewSubject.Stop)?.kind)
        }
        Unit
    }.takeIf { canAddStop }

    val slot = mapSlot.takeIf { dashboard }

    // Where the details of a card open: over the cards on the map; on the dashboard over its map, so the gauges stay in sight.
    val detailWidthPx = with(density) { DetailCardWidth.roundToPx() }
    val detailGapPx = with(density) { DetailCardGap.roundToPx() }
    val detailRight: () -> Int = { slot?.let { it.center.x.roundToInt() + detailWidthPx / 2 } ?: cardsRightPx }
    val detailBottom: () -> Int = {
        when {
            slot == null -> cardsTopPx
            screen.width > screen.height -> dashboardBottomPx + detailGapPx
            else -> slot.bottom.roundToInt() + detailGapPx
        }
    }

    val style = dashboardStyle.takeIf { dashboard }
    val retro = style == DashboardStyle.RETRO
    val leather = if (retro) rememberLeatherPanel(screen.height) else null
    val wholePanel = remember(leather) { leather?.invoke(Offset.Zero) }
    DashboardTheme(style, unitSystem) {
        Box(Modifier.fillMaxSize().background(Cab.colors.page).then(if (wholePanel != null) Modifier.background(wholePanel) else Modifier)) {
            VectorMapView(
                pkg = pkg,
                marker = marker,
                following = following,
                onFollowingChange = { following = it },
                headingUp = headingUp,
                northRequest = northRequest,
                onProblem = { problem = it },
                modifier = if (slot == null) Modifier.fillMaxSize() else {
                    with(density) { Modifier.offset { IntOffset(slot.left.roundToInt(), slot.top.roundToInt()) }.size(slot.width.toDp(), slot.height.toDp()) }
                },
                route = route,
                recolor = when (style) {
                    DashboardStyle.RETRO -> MapRecolor.RETRO
                    DashboardStyle.MODERN -> MapRecolor.MODERN
                    null -> null
                },
                onBearingChange = { bearing = it },
                showSecretRoads = showSecretRoads,
                showTrafficLights = showTrafficLights,
                followZoom = Display.followZoom(speedKmh, turn?.distanceToManeuverM, mapZoom),
                bottomInsetPx = if (dashboard) mapCover.bottom else if (middleIsFree) 0 else bottomInsetPx,
                topInsetPx = if (dashboard) mapCover.top else if (middleIsFree) 0 else topCardsPx,
                rightInsetPx = panelInsetPx,
                onLongPress = { lon, lat ->
                    // Only on the map the game runs, and only while the PC is there to answer.
                    if (live.link == LinkState.CONNECTED) {
                        manifest.destinationAt(live.snapshot, lon, lat)?.let { point ->
                            show(PlacePreview.ofPoint(point.x, point.z))
                        }
                    }
                },
                // A single place goes with a tap elsewhere; a list of places stays, so Previous and Next are not lost to a stray tap.
                onMapClick = {
                    detail = null
                    if ((preview?.items?.size ?: 0) <= 1) putDown()
                },
                focus = focus,
                onFocusScreen = { pinOnScreen = it },
            )

            // Nothing here but the cards and buttons takes a touch: the rest of the screen is the map's.
            MapOverlay(small = minimal) {
                // The keyboard comes up over the cards at the bottom, it does not push them up the map.
                // On a low screen the last row shows by half, so that it is seen to scroll, and what is over the panel keeps room.
                val buttonsMost = minOf(screenHeight * BUTTONS_BELOW, maxOf(screenHeight - RoomOverButtons, ButtonsLeast))
                WithUnder(
                    Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout)).padding(margin),
                    under = {
                        AnimatedVisibility(
                            visible = side == SidePanel.BUTTONS && boxBelow,
                            enter = slideInVertically(tween(240)) { it } + fadeIn(tween(200)),
                            exit = fadeOut(tween(120)),
                        ) { buttonPanel(Modifier.padding(top = EdgeMargin).fillMaxWidth().heightIn(max = buttonsMost)) }
                    },
                ) {
                    BoxWithConstraints(Modifier.fillMaxSize()) {
                        val wide = maxWidth >= WideWidth
                        // Beside the buttons the card gets what is left of the row. Where that is too little for a distance in
                        // full at this text size (a narrow phone, or large text), the buttons take a row of their own above it.
                        val hudScale = minOf(density.fontScale, HudMaxFontScale)
                        val stackTop = !wide && maxWidth - buttonRun - EdgeMargin < (if (minimal) 72.dp + 80.dp * hudScale else 78.dp + 100.dp * hudScale)
                        // Little height, a phone on its side or a small one upright: the cards at the bottom say less.
                        val short = maxHeight < if (wide) ShortHeight else ShortNarrowHeight + ShortNarrowText * hudScale
                        // The buttons under a small upright screen leave no room for the arrival and the other buttons: closing the panel
                        // brings them back.
                        val crowdedOver = side == SidePanel.BUTTONS && boxBelow && maxHeight < CrowdedHeight * hudScale
                        // Too little height, at this text size, for the offers of a stop under the turn: they stand beside it.
                        val offersBeside = maxHeight < ShortHeight * hudScale
                        // Not while already led to a chosen point or looking at one, nor beside the panel, which has buttons for the same
                        // stops, and only while the PC can be asked.
                        val canAsk = live.link == LinkState.CONNECTED && marker != null && preview == null && !besidePanel && !buttonsOver && route?.source != DestinationSource.USER
                        val stops = if (canAsk) Display.stopsToOffer(readings.lowFuel, readings.sleepMinutes, readings.breakMinutes).filterNot { route?.stopsFor(it) == true } else emptyList()
                        // On a small phone with large text the buttons under the turn card would reach its words.
                        val tightTurn = short && !wide && hudScale > 1.1f
                        val turnCard: @Composable () -> Unit = {
                            // The card keeps its last words while it leaves, so it never collapses mid-motion.
                            var lastTurn by remember { mutableStateOf(turn) }
                            var lastRoute by remember { mutableStateOf(route) }
                            if (turn != null) lastTurn = turn
                            if (route != null) lastRoute = route
                            AnimatedVisibility(
                                visible = turn != null && route != null,
                                enter = fadeIn(tween(220)) + expandVertically(tween(240), clip = false),
                                exit = fadeOut(tween(140)) + shrinkVertically(tween(180), clip = false),
                            ) {
                                val shownTurn = lastTurn
                                val shownRoute = lastRoute
                                if (shownTurn != null && shownRoute != null) HudScale {
                                    // The room under the strip leaves with it.
                                    if (dashboard) TurnStrip(shownTurn, shownRoute, Modifier.padding(bottom = 8.dp), fresh)
                                    else TurnCard(shownTurn, shownRoute, fresh = fresh, tight = tightTurn, low = short && !wide)
                                }
                            }
                        }
                        // How far to the next traffic light on the route. The pill keeps its last distance while it leaves.
                        val lightM = turn?.distanceToLightM.takeIf { showTrafficLights && route != null }
                        val lightPill: @Composable (Boolean) -> Unit = { visible ->
                            var lastLightM by remember { mutableStateOf(lightM) }
                            if (lightM != null) lastLightM = lightM
                            Appear(visible && lightM != null) { lastLightM?.let { HudScale { TrafficLightPill(it, fresh) } } }
                        }
                        // All that can be said, always as many and in the order of their weight; those with no words have nothing to say.
                        val said: @Composable () -> List<Said> = {
                            val warnings = Display.tripWarnings(
                                // Nothing to warn of once there.
                                route?.takeUnless { it.arrived }?.game,
                                live.snapshot?.gameTimeMinutes,
                                live.snapshot?.job?.deliveryTimeMinutes,
                                readings.sleepMinutes,
                                vehicle?.fuelRangeKm,
                            ).filterNot { route?.settles(it) == true }
                            listOf(
                                // Another map is chosen here, where it is found to be the wrong one; otherwise the maps are in Settings.
                                Said(
                                    noticeWords(notice),
                                    action = if (notice != MapNotice.MISMATCH) null else {
                                        { ActionButton(stringResource(R.string.map_choose_other), onMaps, kind = ActionKind.QUIET) { tint -> MapsGlyph(tint) } }
                                    },
                                ),
                                Said(
                                    when (routeNotice) {
                                        RouteStatus.NO_ROUTE -> stringResource(R.string.nav_no_route)
                                        RouteStatus.NO_ROUTE_DATA -> stringResource(R.string.nav_no_route_data)
                                        else -> null
                                    },
                                    // What cannot be reached stands in the way of the rest until it goes: the stop added last, or the point.
                                    action = live.route?.takeIf { routeNotice == RouteStatus.NO_ROUTE && live.link == LinkState.CONNECTED }?.let { stuck ->
                                        val last = stuck.vias.lastOrNull()
                                        when {
                                            last != null -> ({ ActionButton(stringResource(R.string.nav_remove_last_stop), { onRemoveStop(last.id) }, kind = ActionKind.QUIET) })
                                            stuck.destination?.source == DestinationSource.USER -> ({ ActionButton(stringResource(R.string.nav_clear_description), onClearDestination, kind = ActionKind.QUIET) })
                                            else -> null
                                        }
                                    },
                                ),
                                Said(problem?.asString(), problem = true),
                                Said(stopProblem?.asString(), problem = true),
                                Said(live.routeProblem?.asString(), problem = true),
                            ) + GameEventKind.entries.map { kind ->
                                Said(news.lastOrNull { it.kind == kind }?.takeIf { readings.shows(TelemetryWidget.EVENTS) }?.let { eventWords(it, gameKind) }, passing = true)
                            } + TripWarning.entries.map { warning ->
                                Said(if (warning in warnings) tripWarningWords(warning, readings.electric) else null, lasting = true)
                            }
                        }
                        val notices: @Composable () -> Unit = {
                            // Under the turn, or beside it on a short screen.
                            lightPill(true)
                            for (one in said()) Banner(one.words, one.problem, one.action)
                            // One that does not fit is left out: the cards of the fuel and the rest open to the same search.
                            if (stops.isNotEmpty()) WhatFits(8.dp) {
                                for (kind in stops) {
                                    ActionButton(
                                        stringResource(if (kind == StopKind.FUEL) R.string.nav_find_fuel else R.string.nav_find_rest),
                                        onClick = { lookUp(kind) },
                                        enabled = !lookingUp,
                                        elevated = true,
                                    ) { tint -> if (kind == StopKind.FUEL) FuelGlyph(tint, 22.dp) else RestGlyph(tint, 22.dp) }
                                }
                            }
                        }
                        val topCards = Modifier.onGloballyPositioned { topCardsPx = (it.positionInRoot().y + it.size.height).roundToInt() }
                        val leftColumn: @Composable (Modifier) -> Unit = { leftModifier ->
                            Column(leftModifier.then(topCards), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                turnCard()
                                notices()
                            }
                        }
                        val chip: @Composable () -> Unit = {
                            val pill: @Composable () -> Unit = {
                                StatusChip(status, statusColor, pulsing = live.isTrying)
                            }
                            // Over small buttons the pill has less width: a word larger than the cards' would break in two.
                            if (minimal) HudScale(pill) else pill()
                        }
                        val clock: @Composable () -> Unit = {
                            val minute = Display.gameMinuteOfDay(live.snapshot?.gameTimeMinutes, 0).takeIf { readings.shows(TelemetryWidget.GAME_TIME) }
                            // On a small phone with large text its row would be the turn card's second line.
                            if (minute != null && !tightTurn) HudScale { GameClock(minute, fresh) }
                        }
                        val toggleButtons = { side = if (side == SidePanel.BUTTONS) null else SidePanel.BUTTONS }
                        val places: @Composable () -> Unit = {
                            Row(Modifier.offset(x = bleed), horizontalArrangement = Arrangement.spacedBy(buttonGap)) {
                                OverlayButton(stringResource(R.string.button_box_title), toggleButtons, emphasized = side == SidePanel.BUTTONS) { tint -> ButtonBoxGlyph(tint) }
                                OverlayButton(stringResource(R.string.map_action_navigate), { side = SidePanel.SEARCH }) { tint -> SearchGlyph(tint) }
                                OverlayButton(stringResource(R.string.map_action_settings), onSettings) { tint -> SettingsGlyph(tint) }
                            }
                        }
                        val cluster: @Composable (Boolean) -> Unit = { oneRow ->
                            if (wide && !besidePanel) {
                                // The chip's words change length, so it goes first: the buttons stay where the thumb finds them.
                                Row(Modifier.offset(y = -bleed), horizontalArrangement = Arrangement.spacedBy(ButtonGap), verticalAlignment = Alignment.CenterVertically) {
                                    clock()
                                    chip()
                                    places()
                                }
                            } else {
                                // Kept narrow, whatever the chip says: the turn card beside it keeps its room. Beside the panel it may be
                                // as wide as the cards under it, which the turn keeps clear of anyway: large text needs that for one row.
                                val most = if (oneRow || (besidePanel && !offersBeside)) maxOf(buttonRun, PanelClusterWidth) else buttonRun
                                Column(Modifier.widthIn(max = most), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(buttonGap)) {
                                    // Side by side while both fit over the buttons; a long state goes under the clock.
                                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                        clock()
                                        chip()
                                    }
                                    // The panel stands where the buttons do, and has its own way to close.
                                    if (!besidePanel) places()
                                }
                            }
                        }
                        val voice: @Composable () -> Unit = {
                            OverlayButton(
                                description = stringResource(if (voiceOn) R.string.nav_voice_off else R.string.nav_voice_on),
                                onClick = { voiceOn = !voiceOn },
                                emphasized = voiceOn,
                            ) { tint -> VoiceGlyph(voiceOn, tint) }
                        }
                        val compass: @Composable () -> Unit = {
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
                        val recenter: @Composable () -> Unit = {
                            OverlayButton(stringResource(R.string.map_action_recenter), { following = true }) { tint -> RecenterGlyph(tint) }
                        }
                        val hasVoice = route != null
                        // Only after the map was moved by hand; a press goes back to the truck.
                        val hasRecenter = marker != null && !following
                        // The compass is the last, and the two that come and go join it from outside.
                        val sideRow: @Composable () -> Unit = {
                            Row(horizontalArrangement = Arrangement.spacedBy(buttonGap)) {
                                Appear(hasRecenter, recenter)
                                Appear(hasVoice, voice)
                                compass()
                            }
                        }
                        val sideButtons: @Composable (Modifier) -> Unit = { sideModifier ->
                            BoxWithConstraints(sideModifier.offset(x = bleed)) {
                                val column = maxHeight >= buttonRun
                                // The compass never moves: down the side it is between the two that come and go, whose places
                                // are kept; where the buttons share a corner it is the last, and they join it from outside.
                                if (column && wide) {
                                    Column(Modifier.align(Alignment.CenterEnd).padding(end = clear), verticalArrangement = Arrangement.spacedBy(buttonGap)) {
                                        Box(Modifier.size(buttonSize)) { Appear(hasVoice, voice) }
                                        compass()
                                        Box(Modifier.size(buttonSize)) { Appear(hasRecenter, recenter) }
                                    }
                                } else if (column) {
                                    Column(Modifier.align(Alignment.BottomEnd), verticalArrangement = Arrangement.spacedBy(buttonGap)) {
                                        Appear(hasRecenter, recenter)
                                        Appear(hasVoice, voice)
                                        compass()
                                    }
                                } else if (!besidePanel || maxHeight >= buttonSize) {
                                    // A short screen has no room for a column of buttons above the cards. Where the panel leaves
                                    // none for a row either, the buttons wait until it is closed: the state is not to be covered.
                                    Box(Modifier.align(Alignment.BottomEnd).padding(end = clear).overflowUp()) { sideRow() }
                                }
                            }
                        }
                        val onClear = onClearDestination.takeIf { live.link == LinkState.CONNECTED }
                        val gauges = Modifier.onGloballyPositioned {
                            gaugesTopPx = it.positionInRoot().y.roundToInt()
                            gaugesRightPx = (it.positionInRoot().x + it.size.width).roundToInt()
                        }
                        if (dashboard) {
                            // The gauges and the map get what the cards leave: they are drawn small on an upright or a short screen.
                            val largeText = density.fontScale > 1.15f
                            val compact = short || !wide || largeText
                            // The map between the gauges is then too low for buttons under the turn: they stand with the others.
                            val lowMap = wide && (short || largeText)
                            // The words beside the gauges grow less than elsewhere: every line more is taken from the gauges and the map.
                            val words = Density(density.density, minOf(density.fontScale, DashboardFontScale))
                            // One thing at a time. A place looked at has the rest of the map.
                            val first = if (preview != null) null else said().firstOrNull { it.words != null }
                            // News on a low map would cover the truck: it takes the place of the arrival until it has gone.
                            val below = first?.takeIf { lowMap && it.passing && route != null }
                            CompositionLocalProvider(LocalDensity provides words) {
                                DashboardLayout(
                                    upright = boxBelow,
                                    onMapPlaced = { mapSlot = it },
                                    onMapCovered = { mapCover = it },
                                    modifier = Modifier.onGloballyPositioned { dashboardBottomPx = (it.positionInRoot().y + it.size.height).roundToInt() },
                                    status = {
                                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                            clock()
                                            chip()
                                        }
                                    },
                                    buttons = {
                                        // On a phone on its side every bit of height is the gauges'.
                                        if (lowMap) CompositionLocalProvider(LocalSmallOverlay provides true) {
                                            Row(Modifier.offset(x = SmallOverlayButtonBleed)) {
                                                Appear(hasVoice && preview == null, voice)
                                                Appear(preview == null, compass)
                                                OverlayButton(stringResource(R.string.button_box_title), toggleButtons, emphasized = side == SidePanel.BUTTONS) { tint -> ButtonBoxGlyph(tint) }
                                                OverlayButton(stringResource(R.string.map_action_navigate), { side = SidePanel.SEARCH }) { tint -> SearchGlyph(tint) }
                                                OverlayButton(stringResource(R.string.map_action_settings), onSettings) { tint -> SettingsGlyph(tint) }
                                            }
                                        } else places()
                                    },
                                    lamps = { LampBar(readings, fresh, dashboardStyle) { openTruck(TruckCard.WARNINGS) } },
                                    turn = { CompositionLocalProvider(LocalSmallOverlay provides compact, turnCard) },
                                    // Under the turn and clear of the truck and the buttons. The offers of a stop are not here: the card
                                    // of what runs out opens to the same button.
                                    overMapTop = {
                                        CompositionLocalProvider(LocalSmallOverlay provides compact) {
                                            val top = first?.takeIf { below == null }?.takeUnless { compact && it.lasting && lightM != null }
                                                // Nor is there room for one under the lanes on a low map.
                                                ?.takeUnless { lowMap && turn?.lanes?.isNotEmpty() == true }
                                            Column(Modifier.padding(end = if (wide) 0.dp else OverlayButtonSize + ButtonGap), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                                lightPill(preview == null && (!compact || top == null))
                                                Banner(top?.words, top?.problem == true, top?.action)
                                            }
                                        }
                                    },
                                    // In the bottom corners of the map, over the arrival and clear of the truck in the middle.
                                    overMapStart = { CompositionLocalProvider(LocalSmallOverlay provides true) { Appear(hasRecenter && preview == null, recenter) } },
                                    overMapEnd = {
                                        // The map is small: its buttons are too.
                                        if (!lowMap) CompositionLocalProvider(LocalSmallOverlay provides true) {
                                            Column {
                                                Appear(hasVoice && preview == null, voice)
                                                Appear(preview == null, compass)
                                            }
                                        }
                                    },
                                    mapRim = Aluminium.takeIf { retro },
                                    panel = leather,
                                    tripFace = RetroTripDisplay.takeIf { retro },
                                    speed = { size, room ->
                                        if (retro) RetroSpeed(readings, size, room, fresh) else ModernSpeed(readings, size, fresh)
                                    },
                                    engine = { size, _ ->
                                        if (retro) RetroEngine(readings, size, fresh) else ModernEngine(readings, size, fresh)
                                    },
                                    instruments = instrumentRoom(readings, dashboardStyle).takeUnless { crowdedOver },
                                    speedInstruments = { if (!crowdedOver) InstrumentRow(readings, bySpeed = true, dashboardStyle, fresh, openFuel) },
                                    engineInstruments = { if (!crowdedOver) InstrumentRow(readings, bySpeed = false, dashboardStyle, fresh, openFuel) },
                                    trip = {
                                        // A place looked at has the room of the trip too.
                                        if (preview == null && !crowdedOver) HudScale {
                                            CompositionLocalProvider(LocalPanelStyle provides dashboardStyle) {
                                                RestPills(readings, fresh, openRest, brief = true)
                                                TruckPills(readings, fresh, openTruck, brief = lowMap, cards = listOf(TruckCard.DAMAGE, TruckCard.JOB), jobDue = true)
                                            }
                                        }
                                    },
                                    arrival = {
                                        val looked = preview
                                        if (looked != null) {
                                            HudScale { PlaceStrip(looked, canNavigate, toPrevious, toNext, lead, stopThere, stopsFull, stopFirst, putDown, brief = short) }
                                        } else if (route != null) {
                                            HudScale {
                                                CompositionLocalProvider(LocalSmallOverlay provides compact) {
                                                    AnimatedContent(below?.words, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(140)) }, contentAlignment = Alignment.BottomStart, label = "dashboardNews") { told ->
                                                        if (told != null) NoticeBanner(told, Modifier.fillMaxWidth().padding(top = 8.dp))
                                                        else ArrivalCard(route, fresh, onClear, openStops, Modifier.fillMaxWidth().padding(top = 8.dp), brief = true, strip = true)
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    searching = sideOpen,
                                    search = { narrow -> sidePanel(Modifier.fillMaxWidth(), narrow) },
                                )
                            }
                        } else if (wide) {
                            MapCorners(
                                clear = clear,
                                leftInColumn = !offersBeside,
                                topLeft = {
                                    BoxWithConstraints {
                                        if (offersBeside) {
                                            val crowded = (besidePanel || stops.isNotEmpty() || notice != MapNotice.NONE) && maxWidth < TurnAndOffersWidth
                                            Row(topCards, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                                CompositionLocalProvider(LocalSmallOverlay provides (minimal || crowded), turnCard)
                                                Column(Modifier.weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(8.dp)) { notices() }
                                            }
                                        } else {
                                            leftColumn(Modifier)
                                        }
                                    }
                                },
                                topRight = {
                                    if (!buttonsOver) BoxWithConstraints(contentAlignment = Alignment.TopEnd) {
                                        if (maxHeight < buttonSize * 2 + ShortGap) {
                                            // Not even two rows of buttons: all of them share the one along the top.
                                            // Beside the panel there is not enough of it: the turn, the clock and the state have it, and
                                            // the buttons wait until the panel is closed.
                                            Row(Modifier.padding(end = clear), horizontalArrangement = Arrangement.spacedBy(ButtonGap)) {
                                                if (!besidePanel) Box(Modifier.offset(y = -bleed)) { sideRow() }
                                                cluster(besidePanel)
                                            }
                                        } else {
                                            Column(
                                                Modifier.fillMaxHeight(),
                                                verticalArrangement = Arrangement.spacedBy(if (short) ShortGap else 12.dp),
                                                horizontalAlignment = Alignment.End,
                                            ) {
                                                Box(Modifier.padding(end = clear)) { cluster(false) }
                                                sideButtons(Modifier.weight(1f))
                                            }
                                        }
                                    }
                                },
                                readings = { HudScale { GaugeCluster(readings, layout, fresh, openFuel, dials = gauges) } },
                                cards = {
                                    if (!buttonsOver) HudCards(
                                        readings, layout, fresh, route, onClear, openStops, openRest, openFuel, openTruck, short, besidePanel = panelInsetPx > 0,
                                        modifier = Modifier.onGloballyPositioned {
                                            cardsTopPx = it.positionInRoot().y.roundToInt()
                                            cardsLeftPx = it.positionInRoot().x.roundToInt()
                                            cardsRightPx = (it.positionInRoot().x + it.size.width).roundToInt()
                                        },
                                    )
                                },
                                modifier = Modifier.fillMaxSize(),
                            )
                        } else {
                            Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                                // The dials and the arrival are measured first, so a large text size takes room from the map and
                                // the cards above them, never from their own lines.
                                if (crowdedOver) {
                                    Box(Modifier.weight(1f).fillMaxWidth()) { Box(topCards) { turnCard() } }
                                } else if (stackTop) {
                                    Column(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopEnd) { cluster(false) }
                                        leftColumn(Modifier.fillMaxWidth())
                                        sideButtons(Modifier.weight(1f).fillMaxWidth())
                                    }
                                } else {
                                    Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                        leftColumn(Modifier.weight(1f))
                                        Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.End) {
                                            cluster(false)
                                            sideButtons(Modifier.weight(1f))
                                        }
                                    }
                                }
                                NarrowHud(
                                    readings, layout, fresh, route.takeUnless { crowdedOver }, onClear, openStops, openRest, openFuel, openTruck, short, tight = tightTurn,
                                    Modifier.onGloballyPositioned {
                                        cardsTopPx = it.positionInRoot().y.roundToInt()
                                        cardsRightPx = (it.positionInRoot().x + it.size.width).roundToInt()
                                    },
                                    gauges,
                                )
                            }
                        }
                    }
                }
                val shown = preview
                if (shown != null && focus != null && !dashboard && !besidePanel) {
                    PlacePopup(shown, { pinOnScreen }, canNavigate, toPrevious, toNext, lead, stopThere, stopsFull, stopFirst, putDown, clear = popupClear)
                }
                detail?.let { shownDetail ->
                    // Nothing to compare with once there.
                    val game = route?.takeUnless { it.arrived }?.game
                    // As for the offer under the turn: not while already led to a chosen point.
                    val findStop: (StopKind) -> (() -> Unit)? = { kind ->
                        {
                            detail = null
                            lookUp(kind)
                        }.takeIf { live.link == LinkState.CONNECTED && marker != null && route?.source != DestinationSource.USER && !lookingUp }
                    }
                    val times = shownDetail.rest
                    if (times != null) {
                        RestDetail(
                            times = times,
                            readings = readings,
                            fresh = fresh,
                            gameTimeMinutes = live.snapshot?.gameTimeMinutes,
                            game = game,
                            onFindRest = findStop(StopKind.REST),
                            onDismiss = { detail = null },
                            right = detailRight,
                            bottom = detailBottom,
                        )
                    } else if (shownDetail == MapDetail.WARNINGS) {
                        if (readings.showsLamps) LampDetail(readings.lamps, fresh, { detail = null }, detailRight, detailBottom)
                    } else if (shownDetail == MapDetail.DAMAGE) {
                        readings.damage?.takeIf { readings.showsDamage }?.let { DamageDetail(it, fresh, findStop(StopKind.REPAIR), { detail = null }, detailRight, detailBottom) }
                    } else if (shownDetail == MapDetail.JOB) {
                        readings.job?.takeIf { readings.showsJob }?.let { JobDetail(it, gameKind, fresh, { detail = null }, detailRight, detailBottom) }
                    } else if (shownDetail == MapDetail.STOPS) {
                        route?.takeIf { it.nextStop != null }?.let { StopsDetail(it, onRemoveStop.takeIf { live.link == LinkState.CONNECTED }, { detail = null }, detailRight, detailBottom) }
                    } else if (readings.shows(TelemetryWidget.FUEL)) {
                        FuelDetail(
                            readings = readings,
                            extras = FuelExtras.of(vehicle),
                            fresh = fresh,
                            game = game,
                            rangeKm = vehicle?.fuelRangeKm,
                            onFindFuel = findStop(StopKind.FUEL),
                            onDismiss = { detail = null },
                            right = detailRight,
                            bottom = detailBottom,
                        )
                    }
                }
                if (choosingButtons) ButtonBoxDialog(buttonBox, onButtonBox, onDismiss = { choosingButtons = false })
                // A wide screen has room beside the map, and the panel takes the place of the buttons along the top; a narrow
                // one has none, and the panel covers it.
                if (!dashboard) Box(Modifier.fillMaxSize().safeDrawingPadding().padding(EdgeMargin)) {
                    AnimatedVisibility(
                        visible = sideOpen,
                        modifier = Modifier.align(Alignment.TopEnd),
                        enter = slideInHorizontally(tween(240)) { it } + fadeIn(tween(200)),
                        exit = slideOutHorizontally(tween(180)) { it } + fadeOut(tween(140)),
                    ) {
                        if (!panelBeside) {
                            // The buttons are pressed while driving: they leave the truck its half of the map.
                            if (sideShown == SidePanel.BUTTONS) buttonPanel(Modifier.width(buttonsOverWidth))
                            else panel(Modifier.fillMaxWidth(), false)
                        } else {
                            // Beside the panel the map is too narrow for a popup clear of the turn and the cards: what the place is
                            // stands under the panel instead, which gives it the height. The keyboard leaves no room for both.
                            Column(Modifier.width(NavigationPanelWidth), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                sidePanel(Modifier.fillMaxWidth().weight(1f, fill = false), false)
                                if (sideOpen && shown != null && focus != null && !WindowInsets.isImeVisible) {
                                    HudScale { PlaceStrip(shown, canNavigate, toPrevious, toNext, lead, stopThere, stopsFull, stopFirst, putDown, brief = screenHeight < ShortHeight * 1.2f) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** What stands at the side of the screen: the search for a place, or the buttons of the game. */
private enum class SidePanel { SEARCH, BUTTONS }

/** What a small card can be open about: the fuel, a time left to a rest, the lamps, the damage, the job or the stops. */
private enum class MapDetail(val rest: RestTimes?) {
    FUEL(null),
    BREAK(RestTimes.BREAK),
    SLEEP(RestTimes.SLEEP),
    BOTH(RestTimes.BOTH),
    WARNINGS(null),
    DAMAGE(null),
    JOB(null),
    STOPS(null),
    ;

    companion object {
        fun of(times: RestTimes): MapDetail = entries.first { it.rest == times }
    }
}

/** How long something that happened is said. */
private const val NEWS_MS = 8_000L

/** Something to say in a [Banner]; [lasting] is what stays true for long, and can wait for what does not. */
private class Said(val words: String?, val problem: Boolean = false, val lasting: Boolean = false, val passing: Boolean = false, val action: (@Composable () -> Unit)? = null)

/** A banner that eases in under the status chip, and out again, when there is something to say. */
@Composable
private fun Banner(words: String?, problem: Boolean = false, action: (@Composable () -> Unit)? = null) {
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
        last?.let { NoticeBanner(it, problem = problem, action = lastAction) }
    }
}

/** From this width the cards have the corners of the screen to themselves; below it they share the width. */
private val WideWidth = 600.dp

/** From this width the Navigate panel stands beside the map; below it, over it. */
private val PanelBesideWidth = 840.dp

/** How much the text size chosen on the device makes of the dashboard's words. */
private const val DashboardFontScale = 1.25f

/** With less height than this between the edges, a wide screen is a phone on its side. */
private val ShortHeight = 360.dp

/** A narrow screen is short with less height than what floats on it takes: this, and this much at the normal text size. */
private val ShortNarrowHeight = 450.dp
private val ShortNarrowText = 210.dp

/** From this width a turn card in its usual size and the offers of a stop fit beside each other. */
private val TurnAndOffersWidth = 508.dp

/** What the popup over a pin takes, with the pin's gap and the status bar: its buttons and edges, and its lines of text. */
private val PopupTopRoom = 146.dp
private val PopupTextRoom = 66.dp

/** What stepping between places takes in the popup, where it has a row of its own. */
private val PopupStepperRow = 60.dp

/** What a pin needs under it to stand clear of the readings. */
private val PinRoom = 24.dp

/** What a pin takes over its place, to stand clear of the turn where it has no popup. */
private val DashboardPinRoom = 44.dp

/** With less width than this, edges included, the popup's buttons no longer fit in a row. */
private val PopupLeastWidth = 336.dp

/** The clock and the state side by side in large text. */
private val PanelClusterWidth = 248.dp

/** Between everything that floats and the edge of the screen. */
private val EdgeMargin = 12.dp

/** The buttons under an upright screen take no more than this share of its height, and leave this room over them, but always have two rows. */
private const val BUTTONS_BELOW = 0.42f
private val RoomOverButtons = 470.dp
private val ButtonsLeast = 230.dp

/** With less height than this over the buttons, only the next turn and the readings are there, at the usual text size. */
private val CrowdedHeight = 440.dp
private val MinimalEdgeMargin = 20.dp

/** Between two buttons side by side, and between two rows of them on a short screen. */
private val ButtonGap = 8.dp
private val ShortGap = 4.dp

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

/** The colors of what floats over the map, and whether it is drawn [small]. */
@Composable
private fun MapOverlay(small: Boolean, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalSmallOverlay provides small) { MapOverlayTheme(content) }
}

/**
 * Rests the bottom of the content on the bottom of the room it is given, and lets it rise out of the top when the room is
 * shorter than it is, so a button group is never half under the bar below.
 */
private fun Modifier.overflowUp(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(minHeight = 0, maxHeight = Constraints.Infinity))
    val height = if (constraints.hasBoundedHeight) minOf(constraints.maxHeight, placeable.height) else placeable.height
    layout(placeable.width, height) { placeable.place(0, height - placeable.height) }
}

/** The content over what stands [under] it, which takes its height first; without any the content has it all. */
@Composable
private fun WithUnder(modifier: Modifier, under: @Composable () -> Unit, content: @Composable () -> Unit) {
    Column(modifier) {
        Box(Modifier.weight(1f).fillMaxWidth()) { content() }
        under()
    }
}

/** A button that pops in and out instead of appearing at once. */
@Composable
private fun Appear(visible: Boolean, content: @Composable () -> Unit) {
    AnimatedVisibility(
        visible = visible,
        enter = scaleIn(tween(180), initialScale = 0.6f) + fadeIn(tween(180)),
        exit = scaleOut(tween(140), targetScale = 0.6f) + fadeOut(tween(120)),
    ) { content() }
}

@Composable
private fun tripWarningWords(warning: TripWarning, electric: Boolean): String = stringResource(
    when (warning) {
        TripWarning.DEADLINE -> R.string.nav_warn_deadline
        TripWarning.SLEEP -> R.string.nav_warn_sleep
        TripWarning.FUEL -> if (electric) R.string.nav_warn_battery else R.string.nav_warn_fuel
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
