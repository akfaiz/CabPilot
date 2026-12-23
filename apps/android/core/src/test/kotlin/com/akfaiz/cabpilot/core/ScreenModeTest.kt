package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.ScreenMode
import kotlin.test.Test
import kotlin.test.assertEquals

class ScreenModeTest {
    @Test
    fun theMapIsTheDefaultAndStandsInForAnUnknownKey() {
        assertEquals(ScreenMode.MAP, AppSettings().screenMode)
        assertEquals(ScreenMode.MAP, ScreenMode.fromKey(null))
        assertEquals(ScreenMode.MAP, ScreenMode.fromKey("cockpit"))
        for (mode in ScreenMode.entries) assertEquals(mode, ScreenMode.fromKey(mode.key))
    }
}