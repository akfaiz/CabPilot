package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.FuelExtras
import kotlin.test.Test
import kotlin.test.assertEquals

class FuelExtrasTest {
    @Test
    fun consumption_is_shown_over_a_hundred_kilometres() {
        val extras = FuelExtras.of(Vehicle(fuelConsumptionLitersPerKm = 0.375f, fuelWarningFactor = 0.15f))
        assertEquals(37.5f, extras.litersPer100Km)
        assertEquals(0.15f, extras.warningShare)
        assertEquals(null, extras.adblue)
    }

    @Test
    fun figures_the_game_does_not_say_or_that_cannot_be_are_left_out() {
        assertEquals(FuelExtras(), FuelExtras.of(null))
        assertEquals(FuelExtras(), FuelExtras.of(Vehicle()))
        assertEquals(FuelExtras(), FuelExtras.of(Vehicle(fuelConsumptionLitersPerKm = 0f, fuelWarningFactor = 1f)))
    }

    @Test
    fun adblue_is_shown_only_for_a_truck_that_has_it() {
        val full = Vehicle(adblueLiters = 40f, adblueCapacityLiters = 80f, adblueWarning = false, adblueConsumptionLitersPerKm = 0.02f)
        assertEquals(FuelExtras.AdBlue(40, 80, 50, low = false, litersPer100Km = 2f), FuelExtras.of(full).adblue)
        assertEquals(FuelExtras.AdBlue(0, 80, 0, low = true, litersPer100Km = null), FuelExtras.of(Vehicle(adblueLiters = 0f, adblueCapacityLiters = 80f, adblueWarning = true)).adblue)
        assertEquals(FuelExtras.AdBlue(12, null, null, low = false, litersPer100Km = null), FuelExtras.of(Vehicle(adblueLiters = 12f)).adblue)
        // Nothing in no tank: a truck without AdBlue.
        assertEquals(null, FuelExtras.of(Vehicle(adblueLiters = 0f)).adblue)
    }
}
