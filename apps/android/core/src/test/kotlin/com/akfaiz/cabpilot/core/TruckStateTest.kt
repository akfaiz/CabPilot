package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.CoachJob
import com.akfaiz.cabpilot.core.domain.CoachStop
import com.akfaiz.cabpilot.core.domain.Damage
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.Blinker
import com.akfaiz.cabpilot.core.presentation.CoachFigures
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.DamagePart
import com.akfaiz.cabpilot.core.presentation.EventNotices
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.Signals
import com.akfaiz.cabpilot.core.presentation.money
import java.util.Locale
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class TruckStateTest {
    @Test
    fun only_the_lamps_the_game_says_are_lit_are_shown() {
        assertEquals(emptyList(), Lamp.lit(null))
        assertEquals(emptyList(), Lamp.lit(Vehicle(parkingBrake = false)))
        assertEquals(listOf(Lamp.PARKING_BRAKE, Lamp.BATTERY, Lamp.ADBLUE), Lamp.lit(Vehicle(adblueWarning = true, batteryVoltageWarning = true, parkingBrake = true)))
    }

    @Test
    fun a_lamp_keeps_its_place_while_dark_and_locked_brakes_take_that_of_the_air() {
        assertEquals(emptyList(), Lamp.onDashboard(null))
        val sound = Vehicle(parkingBrake = false, airPressureWarning = false, airPressureEmergency = false)
        assertEquals(listOf(Lamp.PARKING_BRAKE, Lamp.AIR_PRESSURE), Lamp.onDashboard(sound))
        assertEquals(listOf(Lamp.PARKING_BRAKE, Lamp.BRAKES_LOCKED), Lamp.onDashboard(sound.copy(airPressureWarning = true, airPressureEmergency = true)))
    }

    @Test
    fun a_blinker_is_on_between_its_flashes_and_with_the_hazard_lights() {
        assertEquals(Signals(), Signals.of(null))
        assertEquals(null, Signals.of(Vehicle()).left, "the game does not tell")
        val turning = Signals.of(Vehicle(leftBlinker = true, leftBlinkerLit = false, rightBlinker = false, rightBlinkerLit = false, hazardLights = false))
        assertEquals(Blinker(on = true, lit = false), turning.left)
        assertEquals(Blinker(on = false, lit = false), turning.right)
        val hazard = Signals.of(Vehicle(leftBlinker = false, rightBlinker = false, hazardLights = true, leftBlinkerLit = true, rightBlinkerLit = true))
        assertTrue(hazard.hazard)
        assertEquals(Blinker(on = true, lit = true), hazard.left)
        assertEquals(hazard.left, hazard.right)
        assertEquals(Blinker(on = true, lit = true), Signals.of(Vehicle(rightBlinker = true)).right, "no word of the flashes")
    }

    @Test
    fun the_engine_brake_and_the_retarder_brake_each_on_its_own() {
        assertFalse(Signals.of(Vehicle()).tellsBrakes)
        val off = Signals.of(Vehicle(engineBrake = false, retarderLevel = 0))
        assertTrue(off.tellsBrakes)
        assertFalse(off.braking)
        assertTrue(Signals.of(Vehicle(engineBrake = true, retarderLevel = 0)).braking)
        assertTrue(Signals.of(Vehicle(retarderLevel = 3)).braking)
        assertEquals(9, Signals.of(Vehicle(retarderLevel = 4_294_967_295)).retarder)
    }

    @Test
    fun a_sound_truck_has_no_damage_to_show() {
        assertEquals(null, DamageFigures.of(null))
        assertEquals(null, DamageFigures.of(Damage()))
        assertEquals(null, DamageFigures.of(Damage(engine = 0f, wheels = 0.004f)))
        val figures = DamageFigures.of(Damage(engine = 0f, wheels = 0.31f, cargo = 0.02f))!!
        assertEquals(listOf(DamagePart.ENGINE to 0, DamagePart.WHEELS to 31, DamagePart.CARGO to 2), figures.parts)
        assertEquals(31, figures.worst)
        assertTrue(figures.high)
        assertFalse(DamageFigures.of(Damage(cabin = 0.19f))!!.high)
    }

    @Test
    fun the_job_is_told_by_its_names_and_the_time_left() {
        val job = JobPlaces(
            destinationCity = "rotterdam", destinationCompany = "tradeaux", destinationCityName = "Rotterdam", destinationCompanyName = "Tradeaux",
            sourceCity = "calais", cargo = "Yoghurt", cargoMassKg = 18_000, income = 24_500, deliveryTimeMinutes = 4_600, cargoLoaded = false,
        )
        val figures = JobFigures.of(job, gameTimeMinutes = 4_000)!!
        assertEquals("Tradeaux, Rotterdam", figures.to)
        assertEquals("calais", figures.from, "an id where there is no name")
        assertEquals(600L, figures.dueInMinutes)
        assertFalse(figures.late)
        assertTrue(figures.toPickUp)
        assertTrue(JobFigures.of(job, gameTimeMinutes = 4_600)!!.late)
        assertEquals(null, JobFigures.of(job, gameTimeMinutes = null)!!.dueInMinutes)
        // The game sends an empty job when there is none.
        assertEquals(null, JobFigures.of(JobPlaces(), 0))
        assertEquals(null, JobFigures.of(null, 0))
    }

    @Test
    fun a_coach_job_tells_its_stops_and_who_is_on_board() {
        fun job(next: Int, arrived: Long? = null) = JobPlaces(
            destinationCityName = "Kalmar", cargoLoaded = next > 0,
            coach = CoachJob(
                next = next,
                stops = listOf(
                    CoachStop(kind = "city", id = "malmo", name = "Malmö", departurePlannedMinutes = 100, boarding = 23),
                    CoachStop(kind = "city", id = "trelleborg", arrivedMinutes = arrived, boarding = 6, leaving = 9),
                    CoachStop(name = "Kalmar", leaving = 20),
                ),
            ),
        )
        val waiting = JobFigures.of(job(next = 0), gameTimeMinutes = 70, passengerSatisfaction = 0.555f)!!
        assertTrue(waiting.toPickUp)
        assertEquals("Kalmar", waiting.to, "a tourist stop has no city id, and is a job all the same")
        assertEquals(CoachFigures.Place.entries.drop(1) + CoachFigures.Place.LATER, waiting.coach!!.stops.map { it.place })
        assertEquals(listOf(0, 56), listOf(waiting.coach.onBoard, waiting.coach.satisfactionPercent))
        assertEquals(30L, waiting.coach.departsInMinutes)

        val driving = JobFigures.of(job(next = 1), 110)!!.coach!!
        assertEquals("trelleborg", driving.stops[1].name, "an id where there is no name")
        assertEquals(listOf(23, null), listOf(driving.onBoard, driving.satisfactionPercent))
        assertEquals(null, driving.departsInMinutes)
        assertEquals(14, JobFigures.of(job(next = 1, arrived = 150), 151)!!.coach!!.onBoard)
        assertEquals(20, JobFigures.of(job(next = 2), 170)!!.coach!!.onBoard)
        assertEquals(null, JobFigures.of(JobPlaces(coach = CoachJob(emptyList(), 5)), 0)!!.coach!!.onBoard)
    }

    @Test
    fun money_is_in_the_games_currency() {
        val before = Locale.getDefault()
        Locale.setDefault(Locale.US)
        try {
            assertEquals("€24,500", money(24_500, GameKind.ETS2))
            assertEquals("$550", money(550, GameKind.ATS))
            assertEquals("7", money(7, GameKind.UNKNOWN))
        } finally {
            Locale.setDefault(before)
        }
    }

    @Test
    fun only_what_happens_while_watching_is_news() {
        fun fine(sequence: Long) = GameEvent(sequence, GameEventKind.FINED, amount = 550)
        val notices = EventNotices()
        assertEquals(emptyList(), notices.see("a", listOf(fine(3))), "there before")
        assertEquals(emptyList(), notices.see("a", listOf(fine(3))))
        assertEquals(listOf(fine(4), fine(5)), notices.see("a", listOf(fine(5), fine(4), fine(3))))
        assertEquals(emptyList(), notices.see("a", listOf(fine(5))))
        // Away for a while: what happened meanwhile is old news.
        assertEquals(emptyList(), notices.see(null, emptyList()))
        assertEquals(emptyList(), notices.see("a", listOf(fine(6))))
        // A new session counts from the start, and its first event is news.
        assertEquals(emptyList(), notices.see("b", emptyList()))
        assertEquals(listOf(fine(1)), notices.see("b", listOf(fine(1))))
        assertEquals(emptyList(), notices.see("b", listOf(GameEvent(2, GameEventKind.UNKNOWN))), "a kind this app does not know")
    }
}
