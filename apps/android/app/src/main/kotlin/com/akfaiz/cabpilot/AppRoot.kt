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
import androidx.compose.runtime.Composable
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
import com.akfaiz.cabpilot.ui.components.KeepScreenOn
import com.akfaiz.cabpilot.ui.map.MapScreen
import com.akfaiz.cabpilot.ui.maps.MapsScreen
import com.akfaiz.cabpilot.ui.onboarding.ConfirmScreen
import com.akfaiz.cabpilot.ui.onboarding.OnboardingScreen
import com.akfaiz.cabpilot.ui.onboarding.PermissionScreen
import com.akfaiz.cabpilot.ui.onboarding.RepairScreen
import com.akfaiz.cabpilot.ui.onboarding.ScanScreen
import com.akfaiz.cabpilot.ui.permission.rememberLocalNetworkGate
import com.akfaiz.cabpilot.ui.settings.SettingsScreen
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.SettingsViewModel
import com.akfaiz.cabpilot.ui.uiText

/** Where the person went. Maps and Settings return to Home: the open map, or the map library while no map is open. */
private enum class Destination { HOME, MAPS, SETTINGS }

/** Every screen AppRoot can show. [depth] is how far in from Home it is: a deeper screen slides in, a shallower one slides back. */
private enum class Screen(val depth: Int) {
    LOADING(0), CONFIRM(1), SCAN(1), ONBOARDING(0), PERMISSION(0), REPAIR(0), MAP(0), MAPS(1), SETTINGS(2),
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
    settings: AppSettings,
    version: String,
) {
    val state by model.state.collectAsStateWithLifecycle()
    val maps by mapsModel.state.collectAsStateWithLifecycle()
    val context = LocalContext.current

    var scanning by rememberSaveable { mutableStateOf(false) }
    var destination by rememberSaveable(state.paired?.serverId) { mutableStateOf(Destination.HOME) }
    BackHandler(destination != Destination.HOME) { destination = Destination.HOME }
    // Without a pairing that works, the maps already saved here can still be looked at.
    var offline by rememberSaveable(state.paired?.serverId) { mutableStateOf(false) }
    val network = rememberLocalNetworkGate(onDenied = { model.showProblem(uiText(R.string.permission_denied)) })
    val cameraLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scanning = granted
        if (!granted) model.showProblem(uiText(R.string.camera_denied))
    }

    // The live connection runs only while the permission is held and a PC is paired.
    LaunchedEffect(network.isGranted, state.paired?.serverId) { model.setLocalNetworkAllowed(network.isGranted) }
    LaunchedEffect(state.hasIncomingLink) { if (state.hasIncomingLink) network.withPermission { model.takeIncomingLink() } }
    LaunchedEffect(Unit) { mapsModel.start() }
    // A map that opened (from the library, or when its download finished) is shown, not the library.
    LaunchedEffect(maps.opened) { if (maps.opened != null && destination == Destination.MAPS) destination = Destination.HOME }

    val paired = state.paired
    val offer = state.offer
    KeepScreenOn(settings.keepScreenOn && paired != null && offer == null)

    val terminal = state.live.link == LinkState.NEEDS_REPAIR || state.live.link == LinkState.IDENTITY_CHANGED
    val forget = {
        model.forgetServer()
        destination = Destination.HOME
    }
    val toHome = { destination = Destination.HOME }
    val toMaps = { destination = Destination.MAPS }
    val toSettings = { destination = Destination.SETTINGS }
    val screen = when {
        !state.loaded -> Screen.LOADING
        offer != null -> Screen.CONFIRM
        destination == Destination.SETTINGS -> Screen.SETTINGS
        paired == null && scanning -> Screen.SCAN
        paired == null -> Screen.ONBOARDING
        !network.isGranted -> Screen.PERMISSION
        terminal && !offline -> Screen.REPAIR
        destination == Destination.MAPS || maps.opened == null -> Screen.MAPS
        else -> Screen.MAP
    }
    // Back leaves the camera or a pairing question, not the app. While the PC is being asked there is nothing to undo.
    BackHandler(screen == Screen.SCAN) { scanning = false }
    BackHandler(screen == Screen.CONFIRM && !state.busy) { model.cancelOffer() }
    BackHandler(offline && terminal && screen == Screen.MAPS && maps.opened == null) { offline = false }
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
        when (shown) {
            Screen.LOADING -> Unit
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
            Screen.PERMISSION -> PermissionScreen(state, onRequest = { network.withPermission { } }, onSettings = toSettings)
            Screen.SETTINGS -> SettingsScreen(
                settings = settings,
                // Only while it fades out: opened again after the PC was forgotten, there is none.
                paired = if (screen == Screen.SETTINGS) paired else lastPaired,
                version = version,
                onTheme = settingsModel::setTheme,
                onLayout = settingsModel::setLayout,
                onWidgetShown = settingsModel::setWidgetShown,
                onKeepScreenOn = settingsModel::setKeepScreenOn,
                onHeadingUp = settingsModel::setHeadingUp,
                onShowSecretRoads = settingsModel::setShowSecretRoads,
                onShowTrafficLights = settingsModel::setShowTrafficLights,
                onLanguage = settingsModel::setLanguage,
                onForget = forget,
                onBack = toHome,
            )
            Screen.REPAIR -> lastPaired?.let { shownPaired ->
                RepairScreen(
                    shownPaired.displayName,
                    reason = statusLabel(state.live).first,
                    onPairAgain = forget,
                    onOpenMaps = if (maps.saved.isEmpty()) null else ({ offline = true }),
                )
            }
            Screen.MAPS -> lastPaired?.let { shownPaired ->
                MapsScreen(
                    paired = shownPaired,
                    live = state.live,
                    state = maps,
                    onRefresh = mapsModel::refresh,
                    onOpen = mapsModel::open,
                    onDelete = mapsModel::delete,
                    onDownload = mapsModel::download,
                    onCancelDownload = mapsModel::cancelDownload,
                    onCloseMap = {
                        mapsModel.close()
                        destination = Destination.HOME
                    },
                    // With a map open the library was reached from it; without one the library is Home.
                    onBack = when {
                        maps.opened != null -> toHome
                        terminal -> ({ offline = false })
                        else -> null
                    },
                    onPairAgain = if (terminal) forget else null,
                    onSettings = if (maps.opened == null) toSettings else null,
                )
            }
            Screen.MAP -> lastMap?.let { shownMap ->
                MapScreen(
                    pkg = shownMap,
                    live = state.live,
                    headingUpByDefault = settings.headingUp,
                    showSecretRoads = settings.showSecretRoads,
                    showTrafficLights = settings.showTrafficLights,
                    layout = settings.layout,
                    hiddenWidgets = settings.hiddenWidgets,
                    onMaps = toMaps,
                    onSettings = toSettings,
                    onSetDestination = model::setDestination,
                    onClearDestination = model::clearDestination,
                    onFindStops = model::nearbyStops,
                    onWhereIs = model::whereIs,
                    onSearch = model::searchPlaces,
                )
            }
        }
    }
}
