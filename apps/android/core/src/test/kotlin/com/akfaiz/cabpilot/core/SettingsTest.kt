package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.DrivingView
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.MapZoom
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.SpeechRate
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.core.domain.VoiceSettings

class SettingsTest {
    @Test
    fun a_theme_is_found_by_its_key_and_anything_else_means_system() {
        for (mode in ThemeMode.entries) assertEquals(mode, ThemeMode.fromKey(mode.key))
        assertEquals(ThemeMode.SYSTEM, ThemeMode.fromKey(null))
        assertEquals(ThemeMode.SYSTEM, ThemeMode.fromKey("purple"))
        assertEquals(ThemeMode.entries.size, ThemeMode.entries.map { it.key }.toSet().size)
    }

    @Test
    fun a_language_is_found_by_its_key_and_anything_else_means_the_device_language() {
        for (language in AppLanguage.entries) assertEquals(language, AppLanguage.fromKey(language.key))
        assertEquals(AppLanguage.SYSTEM, AppLanguage.fromKey(null))
        assertEquals(AppLanguage.SYSTEM, AppLanguage.fromKey("klingon"))
        assertEquals(AppLanguage.entries.size, AppLanguage.entries.map { it.key }.toSet().size)
        assertEquals(null, AppLanguage.SYSTEM.tag)
        assertTrue(AppLanguage.entries.filter { it != AppLanguage.SYSTEM }.all { it.tag != null })
    }

    @Test
    fun a_layout_is_found_by_its_key_and_anything_else_means_the_default() {
        for (layout in MapLayout.entries) assertEquals(layout, MapLayout.fromKey(layout.key))
        assertEquals(MapLayout.DIGITAL, MapLayout.fromKey(null))
        assertEquals(MapLayout.DIGITAL, MapLayout.fromKey("neon"))
        assertEquals(MapLayout.entries.size, MapLayout.entries.map { it.key }.toSet().size)
        assertEquals(MapLayout.DIGITAL, AppSettings().layout)
    }

    @Test
    fun a_dashboard_style_is_found_by_its_key_and_anything_else_means_the_default() {
        for (style in DashboardStyle.entries) assertEquals(style, DashboardStyle.fromKey(style.key))
        assertEquals(DashboardStyle.MODERN, DashboardStyle.fromKey(null))
        assertEquals(DashboardStyle.MODERN, DashboardStyle.fromKey("neon"))
        assertEquals(DashboardStyle.entries.size, DashboardStyle.entries.map { it.key }.toSet().size)
    }

    @Test
    fun a_speech_rate_is_found_by_its_key_and_anything_else_means_the_devices_own() {
        for (rate in SpeechRate.entries) assertEquals(rate, SpeechRate.fromKey(rate.key))
        assertEquals(SpeechRate.NORMAL, SpeechRate.fromKey(null))
        assertEquals(SpeechRate.NORMAL, SpeechRate.fromKey("warp"))
        assertEquals(1f, SpeechRate.NORMAL.factor)
        assertEquals(SpeechRate.entries.size, SpeechRate.entries.map { it.key }.toSet().size)
    }

    @Test
    fun the_voice_is_silent_until_asked_and_another_engine_lets_go_of_the_voice() {
        assertEquals(VoiceSettings(on = false, engine = null, voice = null, rate = SpeechRate.NORMAL), AppSettings().voice)
        val chosen = VoiceSettings(on = true, engine = "a", voice = "a1", rate = SpeechRate.FAST)
        assertEquals(VoiceSettings(on = true, engine = "b", voice = null, rate = SpeechRate.FAST), chosen.withEngine("b"))
    }

    @Test
    fun every_look_of_the_driving_screen_can_be_chosen_and_is_the_one_shown() {
        assertEquals(DrivingView.DIGITAL, AppSettings().drivingView)
        for (view in DrivingView.entries) {
            assertEquals(view, AppSettings().withDrivingView(view).drivingView)
            assertEquals(view.mode, AppSettings().withDrivingView(view).screenMode)
        }
        // None is left out: each layout of the map and each style of the dashboard is one.
        assertEquals(MapLayout.entries.toList(), DrivingView.entries.mapNotNull { it.layout })
        assertEquals(DashboardStyle.entries.toList(), DrivingView.entries.mapNotNull { it.style })
    }

    @Test
    fun a_look_of_the_dashboard_leaves_that_of_the_map_as_it_was() {
        val dashboard = AppSettings(layout = MapLayout.CLASSIC).withDrivingView(DrivingView.RETRO)
        assertEquals(MapLayout.CLASSIC, dashboard.layout)
        assertEquals(DashboardStyle.RETRO, dashboard.withDrivingView(DrivingView.MINIMALIST).dashboardStyle)
    }

    @Test
    fun the_map_and_the_dashboard_start_with_what_each_needs() {
        val settings = AppSettings()
        assertEquals(TelemetryWidget.MapDefaults, settings.widgets)
        assertEquals(TelemetryWidget.DashboardDefaults, settings.copy(screenMode = ScreenMode.DASHBOARD).widgets)
        for (mode in ScreenMode.entries) assertEquals(TelemetryWidget.defaults(mode), settings.copy(screenMode = mode).widgets)
        assertTrue(TelemetryWidget.MapDefaults.none { it.dashboardOnly })
        // Neither starts with everything.
        assertTrue(TelemetryWidget.DashboardDefaults.size < TelemetryWidget.entries.size)
        assertTrue(TelemetryWidget.MapDefaults.size < TelemetryWidget.entries.count { !it.dashboardOnly })
    }

    @Test
    fun what_one_screen_shows_does_not_change_the_other() {
        val map = AppSettings().withWidgets(setOf(TelemetryWidget.GEAR))
        assertEquals(setOf(TelemetryWidget.GEAR), map.mapWidgets)
        assertEquals(TelemetryWidget.DashboardDefaults, map.dashboardWidgets)
        val both = map.copy(screenMode = ScreenMode.DASHBOARD).withWidgets(emptySet())
        assertEquals(setOf(TelemetryWidget.GEAR), both.mapWidgets)
        assertEquals(emptySet(), both.widgets)
    }

    @Test
    fun widgets_survive_the_disk() {
        for (widget in TelemetryWidget.entries) assertEquals(setOf(widget), TelemetryWidget.fromKeys(widget.key))
        val all = TelemetryWidget.entries.toSet()
        assertEquals(all, TelemetryWidget.fromKeys(TelemetryWidget.toKeys(all)))
        assertEquals(TelemetryWidget.entries.size, TelemetryWidget.entries.map { it.key }.toSet().size)
        assertEquals("", TelemetryWidget.toKeys(emptySet()))
    }

    @Test
    fun a_break_or_a_sleep_kept_apart_is_the_widget_of_both() {
        for (keys in listOf("break", "sleep", "break,sleep")) assertEquals(setOf(TelemetryWidget.REST), TelemetryWidget.fromKeys(keys))
        assertEquals("fuel,rest", TelemetryWidget.toKeys(TelemetryWidget.fromKeys("fuel,sleep")))
    }

    @Test
    fun unknown_or_missing_widget_keys_name_nothing() {
        assertEquals(emptySet(), TelemetryWidget.fromKeys(null))
        assertEquals(emptySet(), TelemetryWidget.fromKeys(""))
        assertEquals(setOf(TelemetryWidget.FUEL), TelemetryWidget.fromKeys("turbo,fuel,"))
    }

    @Test
    fun a_tablet_on_the_dash_stays_awake_and_the_map_turns_with_the_truck_by_default() {
        val settings = AppSettings()
        assertEquals(ThemeMode.SYSTEM, settings.theme)
        assertEquals(AppLanguage.SYSTEM, settings.language)
        assertTrue(settings.keepScreenOn)
        assertTrue(settings.headingUp)
    }

    @Test
    fun secret_roads_are_shown_until_the_driver_hides_them() {
        assertTrue(AppSettings().showSecretRoads)
    }

    @Test
    fun traffic_lights_are_shown_until_the_driver_hides_them() {
        assertTrue(AppSettings().showTrafficLights)
    }

    @Test
    fun speed_cameras_are_shown_until_the_driver_hides_them() {
        assertTrue(AppSettings().showSpeedCameras)
    }

    @Test
    fun the_slopes_are_shaded_until_the_driver_wants_a_simpler_map() {
        assertEquals(MapType.TERRAIN, AppSettings().mapType)
        assertEquals(MapType.entries, MapType.entries.map { MapType.fromKey(it.key) })
        for (bad in listOf(null, "", "satellite")) assertEquals(MapType.TERRAIN, MapType.fromKey(bad))
    }

    @Test
    fun the_map_zoom_starts_in_the_middle_of_its_steps_and_takes_no_other() {
        assertEquals(100, AppSettings().mapZoom)
        assertEquals(MapZoom.DEFAULT, MapZoom.Steps[MapZoom.Steps.size / 2])
        assertEquals(MapZoom.Steps.sorted(), MapZoom.Steps)
        assertEquals(140, MapZoom.fromStored(140))
        for (bad in listOf(0, -50, 101, 100_000)) assertEquals(MapZoom.DEFAULT, MapZoom.fromStored(bad))
    }
}
