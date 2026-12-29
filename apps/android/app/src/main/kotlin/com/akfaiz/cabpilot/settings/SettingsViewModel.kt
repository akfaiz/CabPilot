package com.akfaiz.cabpilot.settings

import androidx.lifecycle.ViewModel
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import kotlinx.coroutines.flow.StateFlow

class SettingsViewModel(private val repository: SettingsRepository) : ViewModel() {
    val settings: StateFlow<AppSettings> = repository.settings

    fun setTheme(mode: ThemeMode) = repository.update { it.copy(theme = mode) }
    fun setKeepScreenOn(on: Boolean) = repository.update { it.copy(keepScreenOn = on) }
    fun setHeadingUp(on: Boolean) = repository.update { it.copy(headingUp = on) }
    fun setLanguage(language: AppLanguage) = repository.update { it.copy(language = language) }
    fun setShowSecretRoads(on: Boolean) = repository.update { it.copy(showSecretRoads = on) }
    fun setShowTrafficLights(on: Boolean) = repository.update { it.copy(showTrafficLights = on) }
    fun setMapType(type: MapType) = repository.update { it.copy(mapType = type) }
    fun setLayout(layout: MapLayout) = repository.update { it.copy(layout = layout) }
    fun setScreenMode(mode: ScreenMode) = repository.update { it.copy(screenMode = mode) }
    fun setDashboardStyle(style: DashboardStyle) = repository.update { it.copy(dashboardStyle = style) }
    fun setMapZoom(percent: Int) = repository.update { it.copy(mapZoom = percent) }
    fun setButtonBox(buttons: List<BoxButton>) = repository.update { it.copy(buttonBox = buttons) }
    fun setUnits(units: UnitsChoice) = repository.update { it.copy(units = units) }
    fun setVoice(voice: VoiceSettings) = repository.update { it.copy(voice = voice) }
    fun setCheckForUpdates(on: Boolean) = repository.update { it.copy(checkForUpdates = on) }

    /** On the screen as it is now: the map and the dashboard each have their own. */
    fun setWidgetShown(widget: TelemetryWidget, shown: Boolean) =
        repository.update { it.withWidgets(if (shown) it.widgets + widget else it.widgets - widget) }
}
