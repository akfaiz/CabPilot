package com.akfaiz.cabpilot

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.core.AppSettings
import com.akfaiz.cabpilot.core.Freshness
import com.akfaiz.cabpilot.ui.dashboard.DashboardScreen
import com.akfaiz.cabpilot.ui.map.MapScreen
import com.akfaiz.cabpilot.ui.maps.MapsScreen
import com.akfaiz.cabpilot.ui.onboarding.ConfirmScreen
import com.akfaiz.cabpilot.ui.onboarding.OnboardingScreen
import com.akfaiz.cabpilot.ui.onboarding.PermissionScreen
import com.akfaiz.cabpilot.ui.onboarding.ScanScreen
import com.akfaiz.cabpilot.ui.settings.SettingsScreen
import com.akfaiz.cabpilot.ui.theme.CabPilotTheme

private const val LOCAL_NETWORK_PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"

class MainActivity : ComponentActivity() {
    private val model: ConnectionViewModel by viewModels()
    private val settingsModel: SettingsViewModel by viewModels()
    private val mapsModel: MapsViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A link that started the app is handled once, not again after a rotation or recreation.
        if (savedInstanceState == null) handle(intent)
        setContent {
            val settings by settingsModel.settings.collectAsStateWithLifecycle()
            CabPilotTheme(settings.theme) { AppRoot(model, mapsModel, settingsModel, settings, versionName()) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun versionName(): String =
        packageManager.getPackageInfo(packageName, 0).versionName.orEmpty()

    private fun handle(intent: Intent?) {
        val data = intent?.data ?: return
        // The pairing link holds a one-use secret: it goes to the parser and nowhere else.
        if (data.scheme == "cabpilot") model.offerIncomingLink(data.toString())
        setIntent(Intent(Intent.ACTION_MAIN))
    }
}

/** Where the signed-in screens are. Maps and Settings return to Home, which is the open map or the dashboard. */
private enum class Destination { HOME, MAPS, SETTINGS }

@Composable
private fun AppRoot(
    model: ConnectionViewModel,
    mapsModel: MapsViewModel,
    settingsModel: SettingsViewModel,
    settings: AppSettings,
    version: String,
) {
    val state by model.state.collectAsStateWithLifecycle()
    val maps by mapsModel.state.collectAsStateWithLifecycle()
    val context = androidx.compose.ui.platform.LocalContext.current

    var scanning by rememberSaveable { mutableStateOf(false) }
    var destination by rememberSaveable(state.paired?.serverId) { mutableStateOf(Destination.HOME) }
    BackHandler(destination != Destination.HOME) { destination = Destination.HOME }
    var localNetwork by rememberSaveable {
        mutableStateOf(
            Build.VERSION.SDK_INT < 37 ||
                ContextCompat.checkSelfPermission(context, LOCAL_NETWORK_PERMISSION) == PackageManager.PERMISSION_GRANTED,
        )
    }

    // Every action that talks to the PC goes through here. Android 17 silently blocks LAN traffic
    // without the permission, so ask first and continue with the action once it is granted.
    var afterPermission by remember { mutableStateOf<(() -> Unit)?>(null) }
    val localNetworkLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        localNetwork = granted
        val action = afterPermission
        afterPermission = null
        if (granted) action?.invoke() else if (action != null) model.showProblem(uiText(R.string.permission_denied))
    }
    val withLocalNetwork: (() -> Unit) -> Unit = { action ->
        if (localNetwork) {
            action()
        } else {
            afterPermission = action
            localNetworkLauncher.launch(LOCAL_NETWORK_PERMISSION)
        }
    }
    val cameraLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { scanning = it }

    // The live connection runs only while the permission is held and a PC is paired.
    LaunchedEffect(localNetwork, state.paired?.serverId) { model.setLocalNetworkAllowed(localNetwork) }
    LaunchedEffect(state.hasIncomingLink) { if (state.hasIncomingLink) withLocalNetwork { model.takeIncomingLink() } }
    LaunchedEffect(Unit) { mapsModel.start() }
    // The map of the profile the game runs opens by itself, once, when it is saved on this tablet.
    val liveSnapshot = state.live.snapshot
    val liveFresh = state.live.link == LinkState.CONNECTED && state.live.freshness == Freshness.LIVE
    LaunchedEffect(liveSnapshot?.profile?.id, liveSnapshot?.sourceMapId, liveFresh, maps.saved, maps.opening, maps.downloading) {
        mapsModel.follow(liveSnapshot, liveFresh)
    }
    // A map that opened (from the library, or when its download finished) is shown, not the library.
    LaunchedEffect(maps.opened) { if (maps.opened != null && destination == Destination.MAPS) destination = Destination.HOME }

    val paired = state.paired
    val offer = state.offer

    // A tablet on the dash must not go dark: the screen stays on while a PC is paired and the app is in front.
    val view = LocalView.current
    val keepAwake = settings.keepScreenOn && paired != null && offer == null
    DisposableEffect(keepAwake) {
        view.keepScreenOn = keepAwake
        onDispose { view.keepScreenOn = false }
    }

    val terminal = state.live.link == LinkState.NEEDS_REPAIR || state.live.link == LinkState.IDENTITY_CHANGED
    val forget = {
        mapsModel.reset()
        model.forgetServer()
        destination = Destination.HOME
    }
    when {
        !state.loaded -> Unit
        offer != null -> ConfirmScreen(
            offer = offer,
            state = state,
            onConfirm = { withLocalNetwork { model.confirmPairing() } },
            onCancel = model::cancelOffer,
        )
        paired == null && scanning -> ScanScreen(
            onCode = { text ->
                scanning = false
                withLocalNetwork { model.submitLink(text) }
            },
            onCancel = { scanning = false },
        )
        paired == null -> OnboardingScreen(
            state = state,
            onScan = {
                val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
                if (granted) scanning = true else cameraLauncher.launch(Manifest.permission.CAMERA)
            },
            onPaste = { link, host -> withLocalNetwork { model.submitLink(link, host) } },
        )
        !localNetwork -> PermissionScreen(onRequest = { withLocalNetwork { } })
        destination == Destination.SETTINGS -> SettingsScreen(
            settings = settings,
            paired = paired,
            version = version,
            onTheme = settingsModel::setTheme,
            onKeepScreenOn = settingsModel::setKeepScreenOn,
            onHeadingUp = settingsModel::setHeadingUp,
            onForget = forget,
            onBack = { destination = Destination.HOME },
        )
        terminal -> DashboardScreen(paired, state, onMaps = {}, onSettings = { destination = Destination.SETTINGS }, onForget = forget)
        destination == Destination.MAPS -> MapsScreen(
            paired = paired,
            live = state.live,
            state = maps,
            onRefresh = { mapsModel.refresh(paired) },
            onOpen = mapsModel::open,
            onDelete = mapsModel::delete,
            onDownload = { mapsModel.download(paired, it) },
            onCancelDownload = mapsModel::cancelDownload,
            onCloseMap = mapsModel::close,
            onBack = { destination = Destination.HOME },
        )
        maps.opened != null -> MapScreen(
            pkg = maps.opened!!,
            live = state.live,
            headingUpByDefault = settings.headingUp,
            onMaps = { destination = Destination.MAPS },
            onSettings = { destination = Destination.SETTINGS },
            onSetDestination = model::setDestination,
            onClearDestination = model::clearDestination,
        )
        else -> DashboardScreen(
            paired = paired,
            state = state,
            onMaps = { destination = Destination.MAPS },
            onSettings = { destination = Destination.SETTINGS },
            onForget = forget,
        )
    }
}
