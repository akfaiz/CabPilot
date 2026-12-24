package com.akfaiz.cabpilot.ui.permission

import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect

private const val LOCAL_NETWORK_PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"

/**
 * Every action that talks to the PC goes through here. Android 17 silently blocks LAN traffic without the
 * permission, so ask first and continue with the action once it is granted.
 */
@Stable
class LocalNetworkGate internal constructor(
    private val granted: () -> Boolean,
    private val onlyInSettings: () -> Boolean,
    private val ask: (action: () -> Unit) -> Unit,
    private val openSettings: () -> Unit,
) {
    /** Whether the permission is held now. */
    val isGranted: Boolean get() = granted()

    /** It was refused and Android does not ask again: only Android's settings can still allow it. */
    val isOnlyInSettings: Boolean get() = onlyInSettings()

    /** For a button that only allows it: Android's question, or its settings once it no longer asks. */
    fun allow() = if (isOnlyInSettings) openSettings() else withPermission { }

    /** Runs [action] now when the permission is held; otherwise asks for it and runs [action] if it is granted. */
    fun withPermission(action: () -> Unit) {
        if (isGranted) action() else ask(action)
    }
}

/** [onDenied] is called when the person refuses a request that an action was waiting for. */
@Composable
fun rememberLocalNetworkGate(onDenied: () -> Unit): LocalNetworkGate {
    val context = LocalContext.current
    val activity = LocalActivity.current
    fun held() = Build.VERSION.SDK_INT < 37 ||
        ContextCompat.checkSelfPermission(context, LOCAL_NETWORK_PERMISSION) == PackageManager.PERMISSION_GRANTED
    var granted by rememberSaveable { mutableStateOf(held()) }
    var onlyInSettings by rememberSaveable { mutableStateOf(false) }
    // It can also be granted in Android's settings while the app is in the background.
    LifecycleResumeEffect(Unit) {
        granted = held()
        if (granted) onlyInSettings = false
        onPauseOrDispose { }
    }
    var afterPermission by remember { mutableStateOf<(() -> Unit)?>(null) }
    val denied by rememberUpdatedState(onDenied)
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { result ->
        granted = result
        onlyInSettings = !result && activity?.shouldShowRequestPermissionRationale(LOCAL_NETWORK_PERMISSION) != true
        val action = afterPermission
        afterPermission = null
        if (result) action?.invoke() else if (action != null) denied()
    }
    return remember(launcher, context) {
        LocalNetworkGate(
            granted = { granted },
            onlyInSettings = { onlyInSettings },
            ask = { action ->
                afterPermission = action
                launcher.launch(LOCAL_NETWORK_PERMISSION)
            },
            openSettings = {
                context.startActivity(
                    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                )
            },
        )
    }
}
