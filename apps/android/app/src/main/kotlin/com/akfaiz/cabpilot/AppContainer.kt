package com.akfaiz.cabpilot

import android.app.Application
import android.os.Build
import android.os.SystemClock
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.CreationExtras
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.CredentialRepository
import com.akfaiz.cabpilot.core.domain.LanApiFactory
import com.akfaiz.cabpilot.core.data.GitHubReleases
import com.akfaiz.cabpilot.core.data.LanClient
import com.akfaiz.cabpilot.core.data.MapLibrary
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.ServerFinder
import java.io.File
import com.akfaiz.cabpilot.connection.ConnectionViewModel
import com.akfaiz.cabpilot.connection.NsdServerFinder
import com.akfaiz.cabpilot.data.CredentialStore
import com.akfaiz.cabpilot.maps.MapsViewModel
import com.akfaiz.cabpilot.settings.LicenseCatalog
import com.akfaiz.cabpilot.settings.LicensesViewModel
import com.akfaiz.cabpilot.settings.SettingsRepository
import com.akfaiz.cabpilot.settings.SettingsViewModel
import com.akfaiz.cabpilot.updates.ApkInstaller
import com.akfaiz.cabpilot.updates.UpdateViewModel

/**
 * The app's dependencies, built once in one place. View models get what they need through their constructors,
 * so they never create a store, a finder or a client themselves and can be run on the JVM with fakes.
 */
class AppContainer(application: Application) {
    val credentials: CredentialRepository = CredentialStore(application)
    val serverFinder: ServerFinder = NsdServerFinder(application)
    val lan: LanApiFactory = LanApiFactory { LanClient(it) }
    val session = PairedSession(credentials)
    val connections = ConnectionManager(lan, serverFinder, clockMs = { System.nanoTime() / 1_000_000 })
    val settings: SettingsRepository = SettingsRepository(application)
    private val licenses = LicenseCatalog(application.assets::open)
    private val mapsDirectory = File(application.filesDir, "maps")
    private val installer = ApkInstaller(application)
    // The folder of xml/update_paths.xml.
    private val updatesDirectory = File(application.cacheDir, "updates")

    fun connectionViewModel() = ConnectionViewModel(
        session = session,
        lan = lan,
        connections = connections,
        deviceName = { "${Build.MANUFACTURER} ${Build.MODEL}".trim().take(DEVICE_NAME_MAX) },
    )

    fun mapsViewModel() = MapsViewModel(mapsDirectory, MapLibrary(mapsDirectory), lan, session, connections)

    fun settingsViewModel() = SettingsViewModel(settings)

    fun licensesViewModel() = LicensesViewModel(licenses)

    fun updateViewModel() = UpdateViewModel(
        releases = GitHubReleases(),
        installed = installer.installedVersion(),
        fileName = installer::fileName,
        directory = updatesDirectory,
        settings = settings.settings,
        clockMs = SystemClock::elapsedRealtime,
        install = installer::open,
    )

    private companion object {
        const val DEVICE_NAME_MAX = 48
    }
}

/** The application class: it only owns the [AppContainer]. */
class CabPilotApp : Application() {
    val container: AppContainer by lazy { AppContainer(this) }
}

private val CreationExtras.container: AppContainer
    get() = (this[ViewModelProvider.AndroidViewModelFactory.APPLICATION_KEY] as CabPilotApp).container

/** Creates the view models from the [AppContainer] of the running application. */
val AppViewModelFactory: ViewModelProvider.Factory = viewModelFactory {
    initializer { container.connectionViewModel() }
    initializer { container.mapsViewModel() }
    initializer { container.settingsViewModel() }
    initializer { container.licensesViewModel() }
    initializer { container.updateViewModel() }
}
