package com.akfaiz.cabpilot

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.MapStanding
import com.akfaiz.cabpilot.ui.components.KeepScreenOn
import com.akfaiz.cabpilot.ui.components.LocalUpdateOffered
import com.akfaiz.cabpilot.ui.map.MapScreen
import com.akfaiz.cabpilot.ui.map.MapUpdate
import com.akfaiz.cabpilot.ui.maps.MapsScreen
import com.akfaiz.cabpilot.ui.maps.OpeningScreen
import com.akfaiz.cabpilot.ui.onboarding.ConfirmScreen
import com.akfaiz.cabpilot.ui.onboarding.OnboardingScreen
import com.akfaiz.cabpilot.ui.onboarding.PermissionScreen
import com.akfaiz.cabpilot.ui.onboarding.RepairScreen
import com.akfaiz.cabpilot.ui.onboarding.ScanScreen
import com.akfaiz.cabpilot.ui.permission.rememberLocalNetworkGate
import com.akfaiz.cabpilot.ui.settings.DrivingViewScreen
import com.akfaiz.cabpilot.ui.settings.LicenseScreen
import com.akfaiz.cabpilot.ui.settings.LicensesScreen
import com.akfaiz.cabpilot.ui.settings.NavigationSetting
import com.akfaiz.cabpilot.ui.settings.SettingsScreen
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.LicensesViewModel
import com.akfaiz.cabpilot.settings.SettingsViewModel
import com.akfaiz.cabpilot.updates.UpdateViewModel
import com.akfaiz.cabpilot.ui.uiText

/**
 * Where the person went, and where [back] leads from there. Home is the open map, or the map library while no map is open.
 * The library is reached from Settings, or straight from a map that does not fit the game. The looks of the driving screen
 * and the licenses are reached from Settings, and one license from their list.
 */
private enum class Destination {
    HOME, SETTINGS, MAPS, MAPS_FROM_SETTINGS, DRIVING_VIEW, LICENSES, LICENSE;

    val back: Destination get() = when (this) {
        MAPS_FROM_SETTINGS, DRIVING_VIEW, LICENSES -> SETTINGS
        LICENSE -> LICENSES
        HOME, SETTINGS, MAPS -> HOME
    }
    val isMaps: Boolean get() = this == MAPS || this == MAPS_FROM_SETTINGS
}

/** Every screen AppRoot can show; [LIBRARY] is the map library as Home, [MAPS] the same on top of an open map. [depth] is how far in from Home it is: a deeper screen slides in, a shallower one slides back. */
private enum class Screen(val depth: Int) {
    LOADING(0), CONFIRM(1), SCAN(1), ONBOARDING(0), PERMISSION(0), REPAIR(0), LIBRARY(0), MAP(0), SETTINGS(1), MAPS(2),
    DRIVING_VIEW(2), LICENSES(2), LICENSE(3),
}

/** The last value that was not null: a screen that is fading out still needs what it showed, though the state has moved on. */
private class Last<T : Any>(var value: T? = null)

@Composable
private fun <T : Any> rememberLast(value: T?): T? {
    val last = remember { Last<T>() }
    if (value != null) last.value = value
    return last.value
}

/**
 * Chooses the screen. What the screens show comes from the view models; what each action does is theirs too. This
 * only holds what is about this window: where the person is, the camera, and the local network permission.
 */
@Composable
fun AppRoot(
    model: ConnectionViewModel,
    mapsModel: MapsViewModel,
    settingsModel: SettingsViewModel,
    licensesModel: LicensesViewModel,
    updateModel: UpdateViewModel,
    settings: AppSettings,
    version: String,
) {
    val state by model.state.collectAsStateWithLifecycle()
    val maps by mapsModel.state.collectAsStateWithLifecycle()
    val update by updateModel.state.collectAsStateWithLifecycle()
    val context = LocalContext.current

    var scanning by rememberSaveable { mutableStateOf(false) }
    var destination by rememberSaveable(state.paired?.serverId) { mutableStateOf(Destination.HOME) }
    BackHandler(destination != Destination.HOME) { destination = destination.back }
    var license by rememberSaveable { mutableStateOf("") }
    val licenses by licensesModel.state.collectAsStateWithLifecycle()
    val licensesScroll = rememberLazyListState()
    // Without a pairing that works, the maps already saved here can still be looked at.
    var offline by rememberSaveable(state.paired?.serverId) { mutableStateOf(false) }
    // Nor do they need the local network permission.
    var withoutNetwork by rememberSaveable(state.paired?.serverId) { mutableStateOf(false) }
    val network = rememberLocalNetworkGate(onDenied = { model.showProblem(uiText(R.string.permission_denied)) })
    val cameraLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scanning = granted
        if (!granted) model.showProblem(uiText(R.string.camera_denied))
    }

    // The live connection runs only while the permission is held and a PC is paired.
    LaunchedEffect(network.isGranted, state.paired?.serverId) { model.setLocalNetworkAllowed(network.isGranted) }
    // Allowed after all: the refusal is no longer worth a word.
    LaunchedEffect(network.isGranted) {
        if (network.isGranted && state.problem == uiText(R.string.permission_denied)) model.showProblem(null)
    }
    LaunchedEffect(state.hasIncomingLink) { if (state.hasIncomingLink) network.withPermission { model.takeIncomingLink() } }
    // A map that opened (from the library, or when its download finished) is shown, not the library.
    // One that was open already, as after a rotation, leaves the person in the library.
    val openedBefore = remember { Last(maps.opened) }
    LaunchedEffect(maps.opened) {
        if (maps.opened != null && maps.opened !== openedBefore.value && destination.isMaps) destination = Destination.HOME
        openedBefore.value = maps.opened
    }

    val paired = state.paired
    val offer = state.offer
    KeepScreenOn(settings.keepScreenOn && paired != null && offer == null)

    val terminal = state.live.link == LinkState.NEEDS_REPAIR || state.live.link == LinkState.IDENTITY_CHANGED
    val forget = {
        model.forgetServer()
        destination = Destination.HOME
    }
    val toHome = { destination = Destination.HOME }
    val back = { destination = destination.back }
    val toSettings = { destination = Destination.SETTINGS }
    val screen = when {
        !state.loaded -> Screen.LOADING
        offer != null -> Screen.CONFIRM
        destination == Destination.SETTINGS -> Screen.SETTINGS
        // It is of no use without a PC, which may be forgotten elsewhere.
        destination == Destination.DRIVING_VIEW && paired != null -> Screen.DRIVING_VIEW
        destination == Destination.LICENSES -> Screen.LICENSES
        destination == Destination.LICENSE -> Screen.LICENSE
        paired == null && scanning -> Screen.SCAN
        paired == null -> Screen.ONBOARDING
        !network.isGranted && !withoutNetwork -> Screen.PERMISSION
        terminal && !offline -> Screen.REPAIR
        maps.opened == null -> if (maps.resuming) Screen.LOADING else Screen.LIBRARY
        destination.isMaps -> Screen.MAPS
        else -> Screen.MAP
    }
    // Back leaves the camera or a pairing question, not the app.
    BackHandler(screen == Screen.SCAN) { scanning = false }
    BackHandler(screen == Screen.CONFIRM) { model.cancelOffer() }
    BackHandler(offline && terminal && screen == Screen.LIBRARY) { offline = false }
    BackHandler(!network.isGranted && screen == Screen.LIBRARY) { withoutNetwork = false }
    val lastOffer = rememberLast(offer)
    val lastPaired = rememberLast(paired)
    val lastMap = rememberLast(maps.opened)

    AnimatedContent(
        targetState = screen,
        transitionSpec = {
            val deeper = targetState.depth - initialState.depth
            if (deeper == 0) {
                fadeIn(tween(240, delayMillis = 60)) togetherWith fadeOut(tween(140))
            } else {
                // Going in, the new screen comes from the side it is reached from; going back, it returns that way.
                val way = if (deeper > 0) 1 else -1
                (fadeIn(tween(240, delayMillis = 60)) + slideInHorizontally(tween(300)) { way * it / 14 }) togetherWith
                    (fadeOut(tween(140)) + slideOutHorizontally(tween(300)) { -way * it / 14 })
            }
        },
        label = "screen",
    ) { shown ->
        CompositionLocalProvider(LocalUpdateOffered provides (update.offered != null || maps.standing is MapStanding.Newer)) { when (shown) {
            Screen.LOADING -> OpeningScreen()
            Screen.CONFIRM -> lastOffer?.let { shownOffer ->
                ConfirmScreen(
                    offer = shownOffer,
                    state = state,
                    onConfirm = { network.withPermission { model.confirmPairing() } },
                    onCancel = model::cancelOffer,
                )
            }
            Screen.SCAN -> ScanScreen(
                onCode = { text ->
                    scanning = false
                    network.withPermission { model.submitLink(text) }
                },
                onCancel = { scanning = false },
            )
            Screen.ONBOARDING -> OnboardingScreen(
                state = state,
                onScan = {
                    model.showProblem(null)
                    val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
                    if (granted) scanning = true else cameraLauncher.launch(Manifest.permission.CAMERA)
                },
                onPaste = { link, host -> network.withPermission { model.submitLink(link, host) } },
                onSettings = toSettings,
            )
            Screen.PERMISSION -> PermissionScreen(
                state,
                onlyInSettings = network.isOnlyInSettings,
                onRequest = network::allow,
                onOpenMaps = if (maps.saved.isEmpty()) null else ({ withoutNetwork = true }),
                onSettings = toSettings,
            )
            Screen.SETTINGS -> SettingsScreen(
                settings = settings,
                // Only while it fades out: opened again after the PC was forgotten, there is none.
                paired = if (screen == Screen.SETTINGS) paired else lastPaired,
                version = version,
                onTheme = settingsModel::setTheme,
                onDrivingView = { destination = Destination.DRIVING_VIEW },
                onUnits = settingsModel::setUnits,
                onWidgetShown = settingsModel::setWidgetShown,
                onKeepScreenOn = settingsModel::setKeepScreenOn,
                onHeadingUp = settingsModel::setHeadingUp,
                onShowSecretRoads = settingsModel::setShowSecretRoads,
                onShowTrafficLights = settingsModel::setShowTrafficLights,
                onShowSpeedCameras = settingsModel::setShowSpeedCameras,
                onMapType = settingsModel::setMapType,
                onMapZoom = settingsModel::setMapZoom,
                onButtonBox = settingsModel::setButtonBox,
                onVoice = settingsModel::setVoice,
                onLanguage = settingsModel::setLanguage,
                navigation = NavigationSetting(
                    mode = state.live.navigationMode,
                    connected = state.live.link == LinkState.CONNECTED && !state.live.networkBlocked,
                    known = state.live.route != null,
                    problem = state.live.modeProblem,
                ),
                onNavigationMode = model::setNavigationMode,
                // The library would be Home, or not be shown at all.
                onMaps = if (maps.opened != null && (network.isGranted || withoutNetwork)) ({ destination = Destination.MAPS_FROM_SETTINGS }) else null,
                mapStanding = maps.standing,
                update = update,
                onUpdate = updateModel::update,
                onCancelUpdate = updateModel::cancel,
                onCheckForUpdate = updateModel::check,
                onAutomaticUpdateCheck = settingsModel::setCheckForUpdates,
                onLicenses = { destination = Destination.LICENSES },
                onForget = forget,
                onBack = toHome,
            )
            Screen.DRIVING_VIEW -> DrivingViewScreen(settings, onSelect = settingsModel::setDrivingView, onBack = back)
            Screen.LICENSES -> LicensesScreen(
                state = licenses,
                scroll = licensesScroll,
                onLoad = licensesModel::load,
                onOpen = {
                    license = it
                    destination = Destination.LICENSE
                },
                onBack = back,
            )
            Screen.LICENSE -> LicenseScreen(license, licenses, onLoad = licensesModel::show, onBack = back)
            Screen.REPAIR -> lastPaired?.let { shownPaired ->
                RepairScreen(
                    shownPaired.displayName,
                    reason = statusLabel(state.live).first,
                    onPairAgain = forget,
                    onOpenMaps = if (maps.saved.isEmpty()) null else ({ offline = true }),
                )
            }
            Screen.LIBRARY, Screen.MAPS -> lastPaired?.let { shownPaired ->
                MapsScreen(
                    paired = shownPaired,
                    live = state.live,
                    state = maps,
                    onRefresh = mapsModel::refresh,
                    onOpen = mapsModel::open,
                    onDelete = mapsModel::delete,
                    onDownload = mapsModel::download,
                    onUpdate = { mapsModel.update(it.manifest.sha256) },
                    onCancelDownload = mapsModel::cancelDownload,
                    onCloseMap = {
                        mapsModel.close()
                        destination = Destination.HOME
                    },
                    // With a map open the library was reached from somewhere; without one it is Home.
                    onBack = when {
                        shown == Screen.MAPS -> back
                        !network.isGranted -> ({ withoutNetwork = false })
                        terminal -> ({ offline = false })
                        else -> null
                    },
                    onBackToMap = toHome,
                    onPairAgain = if (terminal) forget else null,
                    onAllowNetwork = if (network.isGranted) null else network::allow,
                    onlyInSettings = network.isOnlyInSettings,
                    onSettings = if (shown == Screen.LIBRARY) toSettings else null,
                )
            }
            Screen.MAP -> lastMap?.let { shownMap ->
                MapScreen(
                    pkg = shownMap,
                    live = state.live,
                    update = MapUpdate.of(
                        maps,
                        onUpdate = { mapsModel.update(shownMap.manifest.sha256) },
                        onCancel = mapsModel::cancelDownload,
                        onLater = mapsModel::putOffUpdate,
                    ),
                    headingUpByDefault = settings.headingUp,
                    showSecretRoads = settings.showSecretRoads,
                    showTrafficLights = settings.showTrafficLights,
                    showSpeedCameras = settings.showSpeedCameras,
                    mapType = settings.mapType,
                    mapZoom = settings.mapZoom,
                    layout = settings.layout,
                    screenMode = settings.screenMode,
                    dashboardStyle = settings.dashboardStyle,
                    units = settings.units,
                    shownWidgets = settings.widgets,
                    onMaps = { destination = Destination.MAPS },
                    onSettings = toSettings,
                    onSetDestination = model::setDestination,
                    onClearDestination = model::clearDestination,
                    onAddStop = model::addStop,
                    onRemoveStop = model::removeStop,
                    onFindStops = model::nearbyStops,
                    onWhereIs = model::whereIs,
                    onWayTo = model::wayTo,
                    onSearch = model::searchPlaces,
                    buttonBox = settings.buttonBox,
                    onButtonBox = settingsModel::setButtonBox,
                    onButton = model::pressButton,
                    voice = settings.voice,
                    onVoice = settingsModel::setVoice,
                )
            }
        } }
    }
}
