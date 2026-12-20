package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.AppSettings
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
    fun a_tablet_on_the_dash_stays_awake_and_the_map_turns_with_the_truck_by_default() {
        val settings = AppSettings()
        assertEquals(ThemeMode.SYSTEM, settings.theme)
        assertTrue(settings.keepScreenOn)
        assertTrue(settings.headingUp)
    }
}
