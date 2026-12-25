package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.DistanceText
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.gallonsPer100Miles
import com.akfaiz.cabpilot.core.presentation.milesPerGallon
import com.akfaiz.cabpilot.core.presentation.pounds
import com.akfaiz.cabpilot.core.presentation.roadLength
import com.akfaiz.cabpilot.core.presentation.speed
import com.akfaiz.cabpilot.core.presentation.spokenFeet
import com.akfaiz.cabpilot.core.presentation.temperature
import com.akfaiz.cabpilot.core.presentation.volume
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import java.util.Locale

class UnitsTest {
    @Test
    fun the_units_follow_the_game_unless_the_driver_chose() {
        assertEquals(UnitSystem.IMPERIAL, UnitsChoice.GAME.unitsFor(GameKind.ATS))
        assertEquals(UnitSystem.METRIC, UnitsChoice.GAME.unitsFor(GameKind.ETS2))
        assertEquals(UnitSystem.METRIC, UnitsChoice.GAME.unitsFor(GameKind.UNKNOWN))
        assertEquals(UnitSystem.METRIC, UnitsChoice.METRIC.unitsFor(GameKind.ATS))
        assertEquals(UnitSystem.IMPERIAL, UnitsChoice.IMPERIAL.unitsFor(GameKind.ETS2))
        assertEquals(UnitsChoice.GAME, UnitsChoice.fromKey("furlongs"))
    }

    @Test
    fun a_limit_set_in_miles_per_hour_reads_as_set() {
        // The PC sends meters per second; 55 mph is 24.5872.
        assertEquals(55, Display.speed(24.5872f, UnitSystem.IMPERIAL))
        assertEquals(89, Display.speed(24.5872f, UnitSystem.METRIC))
    }

    @Test
    fun figures_are_converted_for_us_units_and_left_alone_in_metric() {
        assertEquals(62, Display.roadLength(100, UnitSystem.IMPERIAL))
        assertEquals(100, Display.roadLength(100, UnitSystem.METRIC))
        assertEquals(106, Display.volume(400, UnitSystem.IMPERIAL))
        assertEquals(400, Display.volume(400, UnitSystem.METRIC))
        assertEquals(194, Display.temperature(90f, UnitSystem.IMPERIAL))
        assertEquals(90, Display.temperature(90f, UnitSystem.METRIC))
        assertEquals(6.3f, Display.milesPerGallon(37.5f), 0.05f)
        assertEquals(1.7f, Display.gallonsPer100Miles(4f), 0.05f)
        assertEquals(44092, Display.pounds(20_000))
    }

    @Test
    fun distances_are_told_in_feet_up_close_and_in_miles_further_out() {
        val us = { meters: Float -> Display.distance(meters, UnitSystem.IMPERIAL) }
        assertEquals(DistanceText("490", false), us(150f))
        assertEquals(DistanceText("0.2", true), inLocale(Locale.US) { us(305f) })
        assertEquals(DistanceText("7.7", true), inLocale(Locale.US) { us(12_340f) })
        assertEquals(DistanceText("124", true), us(200_000f))
        assertEquals(DistanceText("–", false), us(-1f))
    }

    @Test
    fun a_spoken_cue_is_in_round_feet_or_half_a_mile() {
        assertEquals(1000, Display.spokenFeet(300))
        assertNull(Display.spokenFeet(800))
    }
}
