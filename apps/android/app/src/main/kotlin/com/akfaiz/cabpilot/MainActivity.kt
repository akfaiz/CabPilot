package com.akfaiz.cabpilot

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.ui.theme.CabPilotTheme
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.SettingsViewModel

class MainActivity : ComponentActivity() {
    private val model: ConnectionViewModel by viewModels { AppViewModelFactory }
    private val settingsModel: SettingsViewModel by viewModels { AppViewModelFactory }
    private val mapsModel: MapsViewModel by viewModels { AppViewModelFactory }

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
