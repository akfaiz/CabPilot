package com.akfaiz.cabpilot.ui.components

import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.UnitSystem
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class ReadingsTest {
    /** An absent value is absent, never zero: a truck that is not heard of is not one that stands still. */
    @Test
    fun without_a_snapshot_there_are_no_figures() {
        val readings = Readings.of(null, UnitSystem.METRIC, TelemetryWidget.entries.toSet())
        assertNull(readings.speed)
        assertNull(readings.limit)
        assertNull(readings.fuel)
        assertNull(readings.fuelCapacity)
        assertNull(readings.cruise)
        assertNull(readings.odometer)
        assertFalse(readings.lowFuel)
        assertFalse(readings.overLimit)
    }
}
