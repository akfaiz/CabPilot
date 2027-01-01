package com.akfaiz.cabpilot

import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.DrivingView
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.SpeechRate
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import com.akfaiz.cabpilot.settings.SettingsRepository
import com.akfaiz.cabpilot.settings.SettingsViewModel

/** [SettingsRepository] and [SettingsViewModel] as they behave today. */
class SettingsRepositoryCharacterizationTest {
    private lateinit var app: FakeApplication

    @Before fun setUp() { app = FakeApplication() }
    @After fun tearDown() = app.cleanUp()

    @Test
    fun an_empty_store_gives_the_defaults_system_theme_and_language_screen_on_heading_up() {
        assertEquals(AppSettings(ThemeMode.SYSTEM, keepScreenOn = true, headingUp = true), SettingsRepository(app).settings.value)
    }

    @Test
    fun it_reads_the_twenty_one_keys_from_the_preferences_file_named_settings() {
        app.prefs("settings").edit().putString("theme", "dark").putBoolean("keep_screen_on", false).putBoolean("heading_up", false).putString("language", "id").putBoolean("show_secret_roads", false).putBoolean("show_traffic_lights", false).putBoolean("show_speed_cameras", false).putString("map_type", "plain").putString("layout", "classic").putString("map_widgets", "").putString("dashboard_widgets", "gear,fuel").putString("screen_mode", "dashboard").putString("dashboard_style", "retro").putString("units", "imperial").putInt("map_zoom", 140).putString("button_box", "horn,lights").putBoolean("voice_on", true).putString("speech_engine", "org.example.tts").putString("speech_voice", "id-a").putString("speech_rate", "slow").putBoolean("check_for_updates", false).apply()
        assertEquals(
            AppSettings(ThemeMode.DARK, keepScreenOn = false, headingUp = false, language = AppLanguage.INDONESIAN, showSecretRoads = false, showTrafficLights = false, showSpeedCameras = false, mapType = MapType.PLAIN, layout = MapLayout.CLASSIC, mapWidgets = emptySet(), dashboardWidgets = setOf(TelemetryWidget.GEAR, TelemetryWidget.FUEL), screenMode = ScreenMode.DASHBOARD, dashboardStyle = DashboardStyle.RETRO, units = UnitsChoice.IMPERIAL, mapZoom = 140, buttonBox = listOf(BoxButton.HORN, BoxButton.LIGHTS), voice = VoiceSettings(on = true, engine = "org.example.tts", voice = "id-a", rate = SpeechRate.SLOW), checkForUpdates = false),
            SettingsRepository(app).settings.value,
        )
    }

    @Test
    fun an_unknown_theme_key_falls_back_to_system_without_rewriting_the_file() {
        val prefs = app.prefs("settings")
        prefs.edit().putString("theme", "sepia").apply()
        assertEquals(ThemeMode.SYSTEM, SettingsRepository(app).settings.value.theme)
        assertEquals("sepia", prefs.values["theme"])
    }

    @Test
    fun a_map_zoom_that_cannot_be_chosen_falls_back_to_the_default() {
        app.prefs("settings").edit().putInt("map_zoom", 0).apply()
        assertEquals(100, SettingsRepository(app).settings.value.mapZoom)
    }

    @Test
    fun an_unknown_language_key_falls_back_to_the_device_language_and_is_readable_before_any_view_model() {
        val prefs = app.prefs("settings")
        prefs.edit().putString("language", "klingon").apply()
        assertEquals(AppLanguage.SYSTEM, SettingsRepository.storedLanguage(app))
        prefs.edit().putString("language", "id").apply()
        assertEquals(AppLanguage.INDONESIAN, SettingsRepository.storedLanguage(app))
    }

    @Test
    fun nothing_is_written_until_the_first_update() {
        val prefs = app.prefs("settings")
        SettingsRepository(app)
        assertTrue(prefs.values.isEmpty())
    }

    @Test
    fun an_update_changes_the_flow_at_once_and_writes_all_twenty_one_keys_with_apply_not_commit() {
        val prefs = app.prefs("settings")
        val repository = SettingsRepository(app)
        repository.update { it.copy(theme = ThemeMode.LIGHT) }
        assertEquals(ThemeMode.LIGHT, repository.settings.value.theme)
        assertEquals(
            mapOf("theme" to "light", "keep_screen_on" to true, "heading_up" to true, "language" to "system", "show_secret_roads" to true, "show_traffic_lights" to true, "show_speed_cameras" to true, "map_type" to "terrain", "layout" to "digital", "map_widgets" to "speed,speed_limit,fuel,cruise,warnings,events", "dashboard_widgets" to "speed,speed_limit,engine,gear,fuel,rest,game_time,cruise,warnings,job,events,signals,brakes,coolant,adblue,air_pressure,oil_pressure,battery", "screen_mode" to "map", "dashboard_style" to "modern", "units" to "game", "map_zoom" to 100, "button_box" to "lights,high_beam,beacon,wipers,left_blinker,hazard_lights,right_blinker,engine_brake,parking_brake,differential_lock,trailer,horn", "voice_on" to false, "speech_engine" to "", "speech_voice" to "", "speech_rate" to "normal", "check_for_updates" to true),
            prefs.values,
        )
        assertEquals(1, prefs.applies)
        assertEquals(0, prefs.commits)
    }

    @Test
    fun every_setting_is_written_under_its_own_key() {
        val prefs = app.prefs("settings")
        val repository = SettingsRepository(app)
        repository.update { AppSettings(ThemeMode.DARK, keepScreenOn = false, headingUp = false, language = AppLanguage.ENGLISH, showSecretRoads = false, showTrafficLights = false, showSpeedCameras = false, mapType = MapType.PLAIN, layout = MapLayout.CLASSIC, mapWidgets = emptySet(), dashboardWidgets = setOf(TelemetryWidget.GEAR, TelemetryWidget.FUEL), screenMode = ScreenMode.DASHBOARD, dashboardStyle = DashboardStyle.RETRO, units = UnitsChoice.METRIC, mapZoom = 80, buttonBox = emptyList(), voice = VoiceSettings(on = true, engine = "org.example.tts", voice = "en-b", rate = SpeechRate.FAST), checkForUpdates = false) }
        assertEquals(
            mapOf("theme" to "dark", "keep_screen_on" to false, "heading_up" to false, "language" to "en", "show_secret_roads" to false, "show_traffic_lights" to false, "show_speed_cameras" to false, "map_type" to "plain", "layout" to "classic", "map_widgets" to "", "dashboard_widgets" to "gear,fuel", "screen_mode" to "dashboard", "dashboard_style" to "retro", "units" to "metric", "map_zoom" to 80, "button_box" to "", "voice_on" to true, "speech_engine" to "org.example.tts", "speech_voice" to "en-b", "speech_rate" to "fast", "check_for_updates" to false),
            prefs.values,
        )
        assertEquals(AppSettings(ThemeMode.DARK, false, false, AppLanguage.ENGLISH, false, false, false, MapType.PLAIN, MapLayout.CLASSIC, emptySet(), setOf(TelemetryWidget.GEAR, TelemetryWidget.FUEL), ScreenMode.DASHBOARD, DashboardStyle.RETRO, UnitsChoice.METRIC, 80, emptyList(), VoiceSettings(true, "org.example.tts", "en-b", SpeechRate.FAST), false), SettingsRepository(app).settings.value)
    }

    @Test
    fun an_update_that_changes_nothing_is_still_written() {
        val prefs = app.prefs("settings")
        val repository = SettingsRepository(app)
        repository.update { it }
        repository.update { it }
        assertEquals(2, prefs.applies)
    }

    @Test
    fun the_file_is_read_once_so_a_later_outside_change_is_not_seen() {
        val prefs = app.prefs("settings")
        val repository = SettingsRepository(app)
        prefs.edit().putString("theme", "dark").apply()
        assertEquals(ThemeMode.SYSTEM, repository.settings.value.theme)
    }

    @Test
    fun two_repositories_over_one_file_do_not_see_each_others_updates() {
        val first = SettingsRepository(app)
        val second = SettingsRepository(app)
        first.update { it.copy(headingUp = false) }
        assertTrue(second.settings.value.headingUp)
    }

    @Test
    fun the_view_model_setters_each_change_one_setting() {
        val viewModel = SettingsViewModel(SettingsRepository(app))
        viewModel.setTheme(ThemeMode.DARK)
        viewModel.setKeepScreenOn(false)
        viewModel.setHeadingUp(false)
        viewModel.setLanguage(AppLanguage.INDONESIAN)
        viewModel.setShowSecretRoads(false)
        viewModel.setShowTrafficLights(false)
        viewModel.setShowSpeedCameras(false)
        viewModel.setMapType(MapType.PLAIN)
        viewModel.setDrivingView(DrivingView.CLASSIC)
        viewModel.setMapZoom(60)
        viewModel.setButtonBox(listOf(BoxButton.HORN))
        viewModel.setVoice(VoiceSettings(on = true))
        viewModel.setWidgetShown(TelemetryWidget.FUEL, false)
        viewModel.setWidgetShown(TelemetryWidget.SPEED, false)
        viewModel.setWidgetShown(TelemetryWidget.GEAR, true)
        viewModel.setWidgetShown(TelemetryWidget.SPEED, true)
        viewModel.setDrivingView(DrivingView.MODERN)
        viewModel.setWidgetShown(TelemetryWidget.JOB, false)
        viewModel.setDrivingView(DrivingView.CLASSIC)
        assertEquals(
            AppSettings(ThemeMode.DARK, keepScreenOn = false, headingUp = false, language = AppLanguage.INDONESIAN, showSecretRoads = false, showTrafficLights = false, showSpeedCameras = false, mapType = MapType.PLAIN, layout = MapLayout.CLASSIC, mapWidgets = TelemetryWidget.MapDefaults - TelemetryWidget.FUEL + TelemetryWidget.GEAR, dashboardWidgets = TelemetryWidget.DashboardDefaults - TelemetryWidget.JOB, mapZoom = 60, buttonBox = listOf(BoxButton.HORN), voice = VoiceSettings(on = true)),
            viewModel.settings.value,
        )
        viewModel.setKeepScreenOn(true)
        assertTrue(viewModel.settings.value.keepScreenOn)
        assertFalse(viewModel.settings.value.headingUp)
        assertEquals(
            mapOf("theme" to "dark", "keep_screen_on" to true, "heading_up" to false, "language" to "id", "show_secret_roads" to false, "show_traffic_lights" to false, "show_speed_cameras" to false, "map_type" to "plain", "layout" to "classic", "map_widgets" to "speed,speed_limit,gear,cruise,warnings,events", "dashboard_widgets" to "speed,speed_limit,engine,gear,fuel,rest,game_time,cruise,warnings,events,signals,brakes,coolant,adblue,air_pressure,oil_pressure,battery", "screen_mode" to "map", "dashboard_style" to "modern", "units" to "game", "map_zoom" to 60, "button_box" to "horn", "voice_on" to true, "speech_engine" to "", "speech_voice" to "", "speech_rate" to "normal", "check_for_updates" to true),
            app.prefs("settings").values,
        )
    }
}
