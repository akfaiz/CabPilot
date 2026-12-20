package com.akfaiz.cabpilot

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.ui.components.KeepScreenOn
import com.akfaiz.cabpilot.ui.dashboard.DashboardScreen
import com.akfaiz.cabpilot.ui.map.MapScreen
import com.akfaiz.cabpilot.ui.maps.MapsScreen
import com.akfaiz.cabpilot.ui.onboarding.ConfirmScreen
import com.akfaiz.cabpilot.ui.onboarding.OnboardingScreen
import com.akfaiz.cabpilot.ui.onboarding.PermissionScreen
import com.akfaiz.cabpilot.ui.onboarding.ScanScreen
import com.akfaiz.cabpilot.ui.permission.rememberLocalNetworkGate
import com.akfaiz.cabpilot.ui.settings.SettingsScreen
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.SettingsViewModel
import com.akfaiz.cabpilot.ui.uiText

/** Where the signed-in screens are. Maps and Settings return to Home, which is the open map or the dashboard. */
private enum class Destination { HOME, MAPS, SETTINGS }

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
    val network = rememberLocalNetworkGate(onDenied = { model.showProblem(uiText(R.string.permission_denied)) })
    val cameraLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { scanning = it }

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
    when {
        !state.loaded -> Unit
        offer != null -> ConfirmScreen(
            offer = offer,
            state = state,
            onConfirm = { network.withPermission { model.confirmPairing() } },
            onCancel = model::cancelOffer,
        )
        paired == null && scanning -> ScanScreen(
            onCode = { text ->
                scanning = false
                network.withPermission { model.submitLink(text) }
            },
            onCancel = { scanning = false },
        )
        paired == null -> OnboardingScreen(
            state = state,
            onScan = {
                val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
                if (granted) scanning = true else cameraLauncher.launch(Manifest.permission.CAMERA)
            },
            onPaste = { link, host -> network.withPermission { model.submitLink(link, host) } },
        )
        !network.isGranted -> PermissionScreen(onRequest = { network.withPermission { } })
        destination == Destination.SETTINGS -> SettingsScreen(
            settings = settings,
            paired = paired,
            version = version,
            onTheme = settingsModel::setTheme,
            onKeepScreenOn = settingsModel::setKeepScreenOn,
            onHeadingUp = settingsModel::setHeadingUp,
            onForget = forget,
            onBack = toHome,
        )
        terminal -> DashboardScreen(paired, state, onMaps = {}, onSettings = toSettings, onForget = forget)
        destination == Destination.MAPS -> MapsScreen(
            paired = paired,
            live = state.live,
            state = maps,
            onRefresh = mapsModel::refresh,
            onOpen = mapsModel::open,
            onDelete = mapsModel::delete,
            onDownload = mapsModel::download,
            onCancelDownload = mapsModel::cancelDownload,
            onCloseMap = mapsModel::close,
            onBack = toHome,
        )
        maps.opened != null -> MapScreen(
            pkg = maps.opened!!,
            live = state.live,
            headingUpByDefault = settings.headingUp,
            onMaps = toMaps,
            onSettings = toSettings,
            onSetDestination = model::setDestination,
            onClearDestination = model::clearDestination,
        )
        else -> DashboardScreen(paired = paired, state = state, onMaps = toMaps, onSettings = toSettings, onForget = forget)
    }
}
