package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.InstrumentKind
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class InstrumentsTest {
    private fun one(vehicle: Vehicle, units: UnitSystem = UnitSystem.METRIC) = Instrument.of(vehicle, units).single()

    @Test
    fun there_is_a_gauge_only_for_what_the_game_tells() {
        assertEquals(emptyList(), Instrument.of(null, UnitSystem.METRIC))
        assertEquals(emptyList(), Instrument.of(Vehicle(airPressureKpa = Float.NaN, airPressureWarningKpa = 448f), UnitSystem.METRIC))
        val all = Vehicle(fuelLiters = 300f, adblueLiters = 40f, airPressureKpa = 800f, waterTemperatureC = 85f, oilPressureKpa = 400f, batteryVolts = 27f)
        assertEquals(InstrumentKind.entries, Instrument.of(all, UnitSystem.METRIC).map { it.kind })
        assertEquals(listOf(InstrumentKind.FUEL, InstrumentKind.ADBLUE, InstrumentKind.AIR_PRESSURE), InstrumentKind.entries.filter { it.bySpeed })
    }

    @Test
    fun a_tank_is_told_in_percent_or_where_its_size_is_not_known_in_what_it_holds() {
        assertEquals(Instrument(InstrumentKind.FUEL, 50f, 0.5f, low = 0.15f, alert = true), one(Vehicle(fuelLiters = 300f, fuelCapacityLiters = 600f, fuelWarningFactor = 0.15f, fuelWarning = true)))
        assertEquals(Instrument(InstrumentKind.FUEL, 79f, null), one(Vehicle(fuelLiters = 300f), UnitSystem.IMPERIAL))
        assertEquals(Instrument(InstrumentKind.FUEL, 300f, null), one(Vehicle(fuelLiters = 300f, electric = true), UnitSystem.IMPERIAL))
        assertEquals(Instrument(InstrumentKind.ADBLUE, 50f, 0.5f), one(Vehicle(adblueLiters = 40f, adblueCapacityLiters = 80f)))
    }

    @Test
    fun a_pressure_is_told_in_bar_or_psi_on_the_same_scale() {
        val vehicle = Vehicle(airPressureKpa = 800f, airPressureWarningKpa = 450f)
        val metric = one(vehicle)
        assertEquals(8f, metric.value, 0.01f)
        assertEquals(0.8f, metric.share!!, 0.001f)
        assertEquals(0.45f, metric.low!!, 0.001f)
        val us = one(vehicle, UnitSystem.IMPERIAL)
        assertEquals(116f, us.value, 0.1f)
        assertEquals(metric.share, us.share)
        // The brakes that locked for want of air are a warning too.
        assertTrue(one(vehicle.copy(airPressureEmergency = true)).alert)
        assertEquals(1f, one(Vehicle(oilPressureKpa = 900f)).share)
    }

    @Test
    fun the_coolant_warns_above_a_level() {
        val coolant = one(Vehicle(waterTemperatureC = 80f, waterTemperatureWarningC = 105f), UnitSystem.IMPERIAL)
        assertEquals(176f, coolant.value)
        assertEquals(0.5f, coolant.share!!, 0.001f)
        assertEquals(0.8125f, coolant.high!!, 0.001f)
        assertNull(coolant.low)
        assertEquals(0f, one(Vehicle(waterTemperatureC = -5f)).share)
    }

    @Test
    fun the_batterys_scale_is_that_of_its_system() {
        assertEquals(0.5f, one(Vehicle(batteryVolts = 24f, batteryWarningVolts = 22f)).share!!, 0.001f)
        assertEquals(0.5f, one(Vehicle(batteryVolts = 12f)).share!!, 0.001f)
        // Run down, it is still one of 24 volts; and nothing at all says neither.
        assertEquals(0f, one(Vehicle(batteryVolts = 12f, batteryWarningVolts = 22f)).share)
        assertEquals(0f, one(Vehicle(batteryVolts = 0f)).share)
    }
}
