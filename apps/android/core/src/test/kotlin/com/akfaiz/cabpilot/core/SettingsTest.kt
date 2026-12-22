package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode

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
    fun every_widget_shows_until_it_is_hidden_and_hidden_ones_survive_the_disk() {
        assertEquals(emptySet(), AppSettings().hiddenWidgets)
        for (widget in TelemetryWidget.entries) assertEquals(setOf(widget), TelemetryWidget.fromKeys(widget.key))
        val all = TelemetryWidget.entries.toSet()
        assertEquals(all, TelemetryWidget.fromKeys(TelemetryWidget.toKeys(all)))
        assertEquals(TelemetryWidget.entries.size, TelemetryWidget.entries.map { it.key }.toSet().size)
        assertEquals("", TelemetryWidget.toKeys(emptySet()))
    }

    @Test
    fun unknown_or_missing_widget_keys_hide_nothing() {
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
}
