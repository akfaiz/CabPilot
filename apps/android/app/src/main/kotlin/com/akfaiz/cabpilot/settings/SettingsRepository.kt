package com.akfaiz.cabpilot.settings

import android.content.Context
import androidx.core.content.edit
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.MapZoom
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.SpeechRate
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The driver's choices, kept in the app's private preferences. Reads happen once; the flow is the truth after that. */
class SettingsRepository(context: Context) {
    private val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
    private val _settings = MutableStateFlow(read())
    val settings: StateFlow<AppSettings> = _settings.asStateFlow()

    private fun read(): AppSettings {
        val defaults = AppSettings()
        return AppSettings(
            theme = ThemeMode.fromKey(prefs.getString(THEME, null)),
            keepScreenOn = prefs.getBoolean(KEEP_SCREEN_ON, defaults.keepScreenOn),
            headingUp = prefs.getBoolean(HEADING_UP, defaults.headingUp),
            language = AppLanguage.fromKey(prefs.getString(LANGUAGE, null)),
            showSecretRoads = prefs.getBoolean(SHOW_SECRET_ROADS, defaults.showSecretRoads),
            showTrafficLights = prefs.getBoolean(SHOW_TRAFFIC_LIGHTS, defaults.showTrafficLights),
            showSpeedCameras = prefs.getBoolean(SHOW_SPEED_CAMERAS, defaults.showSpeedCameras),
            mapType = MapType.fromKey(prefs.getString(MAP_TYPE, null)),
            layout = MapLayout.fromKey(prefs.getString(LAYOUT, null)),
            // Nothing kept is the default; an empty list is a driver who hid them all.
            mapWidgets = prefs.getString(MAP_WIDGETS, null)?.let(TelemetryWidget::fromKeys) ?: defaults.mapWidgets,
            dashboardWidgets = prefs.getString(DASHBOARD_WIDGETS, null)?.let(TelemetryWidget::fromKeys) ?: defaults.dashboardWidgets,
            screenMode = ScreenMode.fromKey(prefs.getString(SCREEN_MODE, null)),
            dashboardStyle = DashboardStyle.fromKey(prefs.getString(DASHBOARD_STYLE, null)),
            units = UnitsChoice.fromKey(prefs.getString(UNITS, null)),
            mapZoom = MapZoom.fromStored(prefs.getInt(MAP_ZOOM, defaults.mapZoom)),
            buttonBox = prefs.getString(BUTTON_BOX, null)?.let(BoxButton::fromKeys) ?: defaults.buttonBox,
            voice = VoiceSettings(
                on = prefs.getBoolean(VOICE_ON, defaults.voice.on),
                engine = prefs.getString(SPEECH_ENGINE, null)?.ifEmpty { null },
                voice = prefs.getString(SPEECH_VOICE, null)?.ifEmpty { null },
                rate = SpeechRate.fromKey(prefs.getString(SPEECH_RATE, null)),
            ),
            checkForUpdates = prefs.getBoolean(CHECK_FOR_UPDATES, defaults.checkForUpdates),
        )
    }

    fun update(change: (AppSettings) -> AppSettings) {
        val next = change(_settings.value)
        _settings.value = next
        prefs.edit {
            putString(THEME, next.theme.key)
            putBoolean(KEEP_SCREEN_ON, next.keepScreenOn)
            putBoolean(HEADING_UP, next.headingUp)
            putString(LANGUAGE, next.language.key)
            putBoolean(SHOW_SECRET_ROADS, next.showSecretRoads)
            putBoolean(SHOW_TRAFFIC_LIGHTS, next.showTrafficLights)
            putBoolean(SHOW_SPEED_CAMERAS, next.showSpeedCameras)
            putString(MAP_TYPE, next.mapType.key)
            putString(LAYOUT, next.layout.key)
            putString(MAP_WIDGETS, TelemetryWidget.toKeys(next.mapWidgets))
            putString(DASHBOARD_WIDGETS, TelemetryWidget.toKeys(next.dashboardWidgets))
            putString(SCREEN_MODE, next.screenMode.key)
            putString(DASHBOARD_STYLE, next.dashboardStyle.key)
            putString(UNITS, next.units.key)
            putInt(MAP_ZOOM, next.mapZoom)
            putString(BUTTON_BOX, BoxButton.toKeys(next.buttonBox))
            putBoolean(VOICE_ON, next.voice.on)
            putString(SPEECH_ENGINE, next.voice.engine.orEmpty())
            putString(SPEECH_VOICE, next.voice.voice.orEmpty())
            putString(SPEECH_RATE, next.voice.rate.key)
            putBoolean(CHECK_FOR_UPDATES, next.checkForUpdates)
        }
    }

    companion object {
        private const val FILE = "settings"
        private const val THEME = "theme"
        private const val KEEP_SCREEN_ON = "keep_screen_on"
        private const val HEADING_UP = "heading_up"
        private const val LANGUAGE = "language"
        private const val SHOW_SECRET_ROADS = "show_secret_roads"
        private const val SHOW_TRAFFIC_LIGHTS = "show_traffic_lights"
        private const val SHOW_SPEED_CAMERAS = "show_speed_cameras"
        private const val MAP_TYPE = "map_type"
        private const val LAYOUT = "layout"
        private const val MAP_WIDGETS = "map_widgets"
        private const val DASHBOARD_WIDGETS = "dashboard_widgets"
        private const val SCREEN_MODE = "screen_mode"
        private const val DASHBOARD_STYLE = "dashboard_style"
        private const val UNITS = "units"
        private const val MAP_ZOOM = "map_zoom"
        private const val BUTTON_BOX = "button_box"
        private const val VOICE_ON = "voice_on"
        private const val SPEECH_ENGINE = "speech_engine"
        private const val SPEECH_VOICE = "speech_voice"
        private const val SPEECH_RATE = "speech_rate"
        private const val CHECK_FOR_UPDATES = "check_for_updates"

        /** The chosen language, read straight from the file: the window needs it before any view model exists. */
        fun storedLanguage(context: Context): AppLanguage =
            AppLanguage.fromKey(context.getSharedPreferences(FILE, Context.MODE_PRIVATE).getString(LANGUAGE, null))
    }
}
