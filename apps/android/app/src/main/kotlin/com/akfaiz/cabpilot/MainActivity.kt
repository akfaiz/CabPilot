package com.akfaiz.cabpilot

import android.content.Intent
import android.os.Bundle
import android.content.Context
import androidx.compose.runtime.LaunchedEffect
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.settings.SettingsRepository
import com.akfaiz.cabpilot.settings.inLanguage
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.ui.theme.CabPilotTheme
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.LicensesViewModel
import com.akfaiz.cabpilot.settings.SettingsViewModel
import com.akfaiz.cabpilot.updates.UpdateViewModel

class MainActivity : ComponentActivity() {
    private val model: ConnectionViewModel by viewModels { AppViewModelFactory }
    private val settingsModel: SettingsViewModel by viewModels { AppViewModelFactory }
    private val licensesModel: LicensesViewModel by viewModels { AppViewModelFactory }
    private val mapsModel: MapsViewModel by viewModels { AppViewModelFactory }
    private val updateModel: UpdateViewModel by viewModels { AppViewModelFactory }

    /** The language this window's words were made in; a different choice recreates the window. */
    private var appliedLanguage = AppLanguage.SYSTEM

    override fun attachBaseContext(newBase: Context) {
        appliedLanguage = SettingsRepository.storedLanguage(newBase)
        super.attachBaseContext(newBase.inLanguage(appliedLanguage))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A link that started the app is handled once, not again after a rotation or recreation.
        if (savedInstanceState == null) handle(intent)
        // Before the first frame, so the map library does not flash by on the way to the map.
        mapsModel.start()
        setContent {
            val settings by settingsModel.settings.collectAsStateWithLifecycle()
            LaunchedEffect(settings.language) { if (settings.language != appliedLanguage) recreate() }
            CabPilotTheme(settings.theme) { AppRoot(model, mapsModel, settingsModel, licensesModel, updateModel, settings, versionName()) }
        }
    }

    override fun onStart() {
        super.onStart()
        updateModel.checkIfDue()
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
