package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.DrivingView
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LiveConnection
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.RouteProgress
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Trip
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.presentation.RouteLine
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.overlayLook
import com.akfaiz.cabpilot.ui.components.rememberLeatherPanel
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.DashboardTheme

/** How far down the map the truck stands: on a wide screen, on an upright one, and on the dashboard's own map. */
private const val WIDE_TRUCK = 0.66f
private const val UPRIGHT_TRUCK = 0.58f
private const val DASHBOARD_TRUCK = 0.62f

/** Among road signs it drives beside those on the map: how far across that, and down. */
private const val SIGNS_TRUCK_ACROSS = 0.7f
private const val SIGNS_TRUCK = 0.72f

/** In the cockpit, under the tape of the heading. */
private const val COCKPIT_TRUCK = 0.7f

/**
 * The driving screen as [view] would show it in this very window, or in it on its side, made small: the real cards, gauges and buttons, in the
 * driver's own units and with what they chose to see, on a made-up drive over a [MapPicture]. It is only to be looked at:
 * it takes no touch and no focus, and a screen reader passes it by.
 *
 * That is a whole screen to build, so it is an empty frame of the same size until [drawn], and is kept as a picture from then on: moving it draws nothing again.
 */
@Composable
internal fun DrivingPreview(view: DrivingView, settings: AppSettings, modifier: Modifier = Modifier, drawn: Boolean = true) {
    val whole = LocalWindowInfo.current.containerSize
    // A dashboard is only ever seen on its side.
    val window = if (view.mode == ScreenMode.DASHBOARD) IntSize(maxOf(whole.width, whole.height), minOf(whole.width, whole.height)) else whole
    if (window.width <= 0 || window.height <= 0) return
    val device = LocalDensity.current
    // The system's bars take their room here too, though they are not drawn: how much fits goes by what they leave.
    val bars = WindowInsets.systemBars.union(WindowInsets.displayCutout).asPaddingValues()
    Box(modifier.fillMaxWidth().aspectRatio(window.width.toFloat() / window.height).clearAndSetSemantics {}.focusProperties { canFocus = false }) {
        if (drawn) BoxWithConstraints(Modifier.fillMaxSize().graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }) {
            // A coarser density makes everything small and still leaves it to be laid out as on the whole window, and sharp.
            val density = Density(device.density * constraints.maxWidth / window.width, device.fontScale)
            CompositionLocalProvider(LocalDensity provides density) {
                SmallScreen(view, settings, density, IntSize(constraints.maxWidth, constraints.maxHeight), bars)
            }
        }
        // Over everything, so that a press is one on the whole and not on a button in it.
        Box(Modifier.matchParentSize().pointerInput(Unit) {})
    }
}

/** What [MapScreen] draws, on a screen of this [size] in pixels and clear of its [bars]. */
@Composable
private fun SmallScreen(view: DrivingView, settings: AppSettings, density: Density, size: IntSize, bars: PaddingValues) {
    val dashboard = view.mode == ScreenMode.DASHBOARD
    val minimal = view.layout == MapLayout.MINIMALIST
    val units = settings.units.unitsFor(GameKind.UNKNOWN)
    val state = remember { MapScreenState(mutableStateOf(true), mutableStateOf(true), mutableStateOf(null), mutableStateOf(null)) }
    val places = remember { HudPlaces() }
    // Nothing here keeps clear of where the cards came to stand, which changes whenever the page is scrolled.
    val room = remember(density, size, dashboard, minimal) {
        Snapshot.withoutReadObservation { MapRoom(density, size, dashboard, minimal, side = null, places) }
    }
    val leather = if (view.style == DashboardStyle.RETRO) rememberLeatherPanel(size.height) else null
    val panel = remember(leather) { leather?.invoke(Offset.Zero) }
    DashboardTheme(view.style, units, wholeWindow = false) {
        val (status) = statusLabel(SampleLive)
        val drive = Drive(
            live = SampleLive,
            marker = LiveMarker(0.0, 0.0, 0.0),
            notice = MapNotice.NONE,
            route = SampleRoute,
            routeStatus = null,
            turn = SampleLive.snapshot?.guidance,
            readings = Readings.of(SampleLive.snapshot, units, settings.widgetsOf(view.mode)),
            news = emptyList(),
            status = status,
            showTrafficLights = settings.showTrafficLights,
        )
        val hud = Hud(state, drive, SampleRoute, room, places, settings.voice.on, NoActions)
        val look = mapLook(view.style)
        Box(Modifier.fillMaxSize().background(Cab.colors.page).then(if (panel != null) Modifier.background(panel) else Modifier)) {
            if (!dashboard) MapPicture(look, if (room.upright) UPRIGHT_TRUCK else WIDE_TRUCK, Modifier.fillMaxSize())
            MapOverlay(room.small, overlayLook(view.layout ?: settings.layout, view.style)) {
                BoxWithConstraints(Modifier.fillMaxSize().padding(bars).padding(room.margin)) {
                    val fit = HudFit(maxWidth, maxHeight, room)
                    val style = view.style
                    if (style != null) {
                        val picture: @Composable () -> Unit = {
                            if (style == DashboardStyle.SIGNS) MapPicture(look, SIGNS_TRUCK, Modifier.fillMaxSize(), SIGNS_TRUCK_ACROSS)
                            else MapPicture(look, if (style == DashboardStyle.COCKPIT) COCKPIT_TRUCK else DASHBOARD_TRUCK, Modifier.fillMaxSize())
                        }
                        DashboardHud(hud, fit, style, leather = null, NoChoice, picture, search = {})
                    } else {
                        MapHud(hud, fit, view.layout ?: settings.layout)
                    }
                }
            }
        }
    }
}

private val NoActions = HudActions({}, {}, {}, {}, {}, {}, {})

private val NoChoice = PlaceChoice(canNavigate = false, {}, onAddStop = null, stopsFull = false, stopFirst = false, {}, {}, {})

private const val NOW_MINUTES = 10 * 24 * 60L + 14 * 60 + 25

/** A truck well on its way and with nothing the matter, so that nothing is red. */
private val SampleLive = LiveState(
    LiveConnection(
        link = LinkState.CONNECTED,
        freshness = Freshness.LIVE,
        guides = true,
        snapshot = TelemetrySnapshot(
            schemaVersion = 1,
            sessionId = "",
            sequence = 1,
            timestampMs = 0,
            gameStatus = GameStatus.DRIVING,
            game = GameKind.UNKNOWN,
            vehicle = Vehicle(
                speedMps = 21.7f, engineRpm = 1250f, gear = 11, cruiseControlMps = 22.3f, odometerKm = 148_230f,
                fuelLiters = 520f, fuelCapacityLiters = 800f, fuelRangeKm = 1450f, fuelWarning = false, fuelWarningFactor = 0.15f,
                adblueLiters = 52f, adblueCapacityLiters = 80f, adblueWarning = false,
                parkingBrake = false, airPressureWarning = false, airPressureEmergency = false, oilPressureWarning = false,
                waterTemperatureWarning = false, batteryVoltageWarning = false,
                waterTemperatureC = 84f, waterTemperatureWarningC = 105f, airPressureKpa = 860f, airPressureWarningKpa = 450f,
                oilPressureKpa = 380f, oilPressureWarningKpa = 70f, batteryVolts = 27.8f, batteryWarningVolts = 22f,
                leftBlinker = false, rightBlinker = true, leftBlinkerLit = false, rightBlinkerLit = true, hazardLights = false,
                parkingLights = true, lowBeam = true, highBeam = false, beacon = false, differentialLock = false,
                engineBrake = false, retarderLevel = 0, restStopMinutes = 8 * 60, mandatoryBreakMinutes = 3 * 60 + 15,
            ),
            navigation = Navigation(remainingDistanceM = 214_000f, remainingTimeS = 10_500f, speedLimitMps = 22.3f),
            gameTimeMinutes = NOW_MINUTES,
            job = JobPlaces(destinationCityName = "Lyon", destinationCity = "lyon", deliveryTimeMinutes = NOW_MINUTES + 6 * 60 + 40, cargoLoaded = true, cargoMassKg = 18_000),
            guidance = Guidance(revision = 1, turn = Turn.RIGHT, distanceM = 350f),
        ),
    ),
)

private val SampleRoute = RouteOnMap(
    drawn = RouteLine(points = emptyList(), destination = null, stops = emptyList()),
    label = "Lyon",
    source = DestinationSource.JOB,
    progress = RouteProgress(revision = 1, remainingDistanceM = 11_200f, remainingTimeS = 560f, offRouteM = 0f, arrived = false, ferryDistanceM = 0f),
    lengthM = 18_000f,
    timeS = 900f,
    game = GameFigures(distanceM = 214_000f, timeS = 10_500f),
    trip = Trip(doneM = 0f),
)
