package com.akfaiz.cabpilot.ui.components

import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.TripWarning
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.InstrumentKind
import com.akfaiz.cabpilot.core.presentation.JobFigures
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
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

    /** A scale must not be red past the limit while the figure still reads the limit. */
    @Test
    fun the_scale_waits_at_the_limit_until_the_figure_is_past_it() {
        fun scale(speed: Int, exact: Float) = Readings.of(null, UnitSystem.METRIC, emptySet()).copy(speed = speed, limit = 80, exactSpeed = exact).scaleSpeed
        assertEquals(79.6f, scale(80, 79.6f))
        assertEquals(80f, scale(80, 80.4f))
        assertEquals(80.6f, scale(81, 80.6f))
    }

    @Test
    fun the_break_says_both_times_where_they_are_the_same() {
        fun rests(toBreak: Int?, toSleep: Int?, shown: Set<TelemetryWidget> = setOf(TelemetryWidget.REST)) =
            Readings.of(null, UnitSystem.METRIC, shown).copy(breakMinutes = toBreak, sleepMinutes = toSleep)
        assertEquals(2, rests(200, 600).restFigures)
        assertFalse(rests(200, 600).restsMerged)
        assertEquals(1, rests(200, 200).restFigures)
        assertTrue(rests(200, 200).restsMerged)
        // Both read "Now".
        assertTrue(rests(0, -5).restsMerged)
        assertEquals(1, rests(null, 600).restFigures)
        assertTrue(rests(null, 600).showsSleep)
        assertEquals(0, rests(200, 600, shown = emptySet()).restFigures)
    }

    @Test
    fun what_does_not_last_to_the_destination_is_red() {
        val calm = Readings.of(null, UnitSystem.METRIC, setOf(TelemetryWidget.REST)).copy(
            breakMinutes = 200, sleepMinutes = 600, instruments = listOf(Instrument(InstrumentKind.FUEL, 50f, 0.5f), Instrument(InstrumentKind.ADBLUE, 50f, 0.5f)),
        )
        assertFalse(calm.fuelAlert || calm.breakAlert || calm.sleepAlert)
        val warned = calm.warnedOf(setOf(TripWarning.SLEEP, TripWarning.FUEL))
        assertTrue(warned.fuelAlert && warned.sleepAlert)
        assertEquals(listOf(true, false), warned.instruments.map { it.alert })
        // A long way has several breaks; one that says the sleep too is as red as that.
        assertFalse(warned.breakAlert)
        assertTrue(warned.copy(breakMinutes = 600).breakAlert)
        assertTrue(calm.copy(breakMinutes = 59).breakAlert)
        assertFalse(calm.warnedOf(setOf(TripWarning.DEADLINE)).run { fuelAlert || sleepAlert })
    }

    @Test
    fun the_time_of_a_job_is_red_once_it_is_up_or_too_short() {
        fun due(minutes: Long) = Readings.of(null, UnitSystem.METRIC, setOf(TelemetryWidget.JOB))
            .copy(job = JobFigures.of(JobPlaces(cargo = "Yoghurt", deliveryTimeMinutes = 1_000 + minutes), gameTimeMinutes = 1_000))
        assertFalse(due(600).jobAlert)
        assertTrue(due(0).jobAlert)
        assertTrue(due(600).warnedOf(setOf(TripWarning.DEADLINE)).jobAlert)
        assertFalse(due(600).warnedOf(setOf(TripWarning.SLEEP)).jobAlert)
    }

    @Test
    fun a_hidden_reading_does_not_tell_of_its_stop() {
        val readings = Readings.of(null, UnitSystem.METRIC, setOf(TelemetryWidget.FUEL))
        assertTrue(readings.tells(StopKind.FUEL))
        assertFalse(readings.tells(StopKind.REST))
    }
}
