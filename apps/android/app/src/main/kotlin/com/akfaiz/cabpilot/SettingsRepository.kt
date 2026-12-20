package com.akfaiz.cabpilot

import android.app.Application
import android.content.Context
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import com.akfaiz.cabpilot.core.AppSettings
import com.akfaiz.cabpilot.core.ThemeMode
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
        )
    }

    fun update(change: (AppSettings) -> AppSettings) {
        val next = change(_settings.value)
        _settings.value = next
        prefs.edit {
            putString(THEME, next.theme.key)
            putBoolean(KEEP_SCREEN_ON, next.keepScreenOn)
            putBoolean(HEADING_UP, next.headingUp)
        }
    }

    private companion object {
        const val FILE = "settings"
        const val THEME = "theme"
        const val KEEP_SCREEN_ON = "keep_screen_on"
        const val HEADING_UP = "heading_up"
    }
}

class SettingsViewModel(application: Application) : AndroidViewModel(application) {
    private val repository = SettingsRepository(application)
    val settings: StateFlow<AppSettings> = repository.settings

    fun setTheme(mode: ThemeMode) = repository.update { it.copy(theme = mode) }
    fun setKeepScreenOn(on: Boolean) = repository.update { it.copy(keepScreenOn = on) }
    fun setHeadingUp(on: Boolean) = repository.update { it.copy(headingUp = on) }
}
