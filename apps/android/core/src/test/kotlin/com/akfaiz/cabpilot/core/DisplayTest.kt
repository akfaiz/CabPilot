package com.akfaiz.cabpilot.core

import kotlin.math.PI
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.core.presentation.RoadFigures
import com.akfaiz.cabpilot.core.presentation.TripWarning

class DisplayTest {
    @Test
    fun a_trip_is_warned_about_only_when_the_game_figures_show_it() {
        // 100 km and 2 h of game time to go.
        val game = GameFigures(100_000f, 7_200f)
        assertEquals(emptyList(), Display.tripWarnings(game, 1_000, 1_120, 120, 100f), "just enough of each")
        assertEquals(TripWarning.entries, Display.tripWarnings(game, 1_000, 1_119, 119, 99f))
        assertEquals(emptyList(), Display.tripWarnings(game, null, 1, null, null), "what the game does not say is not guessed")
        assertEquals(emptyList(), Display.tripWarnings(game, 1_000, null, null, 0f))
        assertEquals(emptyList(), Display.tripWarnings(null, 1_000, 1, 0, 1f), "no figures, no warnings")
    }

    @Test
    fun a_ferry_counts_for_the_deadline_but_not_for_sleep_or_fuel() {
        // 1,050 km and 58 h aboard, 4 km and 11 minutes on the road.
        val game = GameFigures(1_054_419f, 209_486f, RoadFigures(4_419f, 686f))
        assertEquals(emptyList(), Display.tripWarnings(game, 325_530, 332_009, 655, 448f))
        assertEquals(listOf(TripWarning.DEADLINE), Display.tripWarnings(game, 325_530, 329_000, 655, 448f))
        assertEquals(listOf(TripWarning.SLEEP, TripWarning.FUEL), Display.tripWarnings(game, null, null, 11, 4f))
        assertEquals(643, Display.restSpareMinutes(game, 655))
        assertEquals(443, Display.fuelSpareKm(game, 448f))

        val unknown = game.copy(road = null)
        assertEquals(listOf(TripWarning.DEADLINE), Display.tripWarnings(unknown, 325_530, 329_000, 1, 1f), "not guessed")
        assertNull(Display.restSpareMinutes(unknown, 655))
        assertNull(Display.fuelSpareKm(unknown, 448f))
    }

    private fun bearing(headingRad: Double) = Display.compassBearingDegrees(headingRad)

    @Test
    fun the_protocol_headings_become_the_compass_directions_people_expect() {
        // docs/protocol/lan-api-v1.md: 0 north, pi/2 west, pi south, 3pi/2 east (counterclockwise).
        assertEquals(0.0, bearing(0.0), 1e-9)
        assertEquals(270.0, bearing(PI / 2), 1e-9)
        assertEquals(180.0, bearing(PI), 1e-9)
        assertEquals(90.0, bearing(3 * PI / 2), 1e-9)
        assertEquals("N", Display.compassPoint(bearing(0.0)))
        assertEquals("W", Display.compassPoint(bearing(PI / 2)))
        assertEquals("S", Display.compassPoint(bearing(PI)))
        assertEquals("E", Display.compassPoint(bearing(3 * PI / 2)))
    }

    @Test
    fun the_bearing_is_always_in_zero_to_under_360() {
        var h = -1.0
        while (h < 14.0) {
            val b = bearing(h)
            assertTrue(b >= 0.0 && b < 360.0, "heading $h gave $b")
            h += 0.0137
        }
        // Just below a full turn must not print as 360.
        assertTrue(bearing(2 * PI - 1e-12) < 360.0)
        assertTrue(bearing(1e-18) < 360.0)
    }

    @Test
    fun points_round_to_the_nearest_eighth() {
        assertEquals("N", Display.compassPoint(359.0))
        assertEquals("N", Display.compassPoint(22.4))
        assertEquals("NE", Display.compassPoint(22.6))
        assertEquals("NE", Display.compassPoint(45.0))
        assertEquals("NW", Display.compassPoint(315.0))
        assertEquals("N", Display.compassPoint(-10.0))
    }

    @Test
    fun a_real_recorded_row_points_where_the_drive_went() {
        // docs/protocol/fixtures/heading-convention.csv: the real drive headed roughly east-northeast
        // at the start; the exact check is in the Rust tests. Here: a heading of 0.25 turns is west.
        assertEquals("W", Display.compassPoint(bearing(0.25 * 2 * PI)))
    }

    @Test
    fun gears_and_speed() {
        assertEquals("R2", Display.gearLabel(-2))
        assertEquals("N", Display.gearLabel(0))
        assertEquals("12", Display.gearLabel(12))
        assertEquals("–", Display.gearLabel(null))
        assertEquals(81, Display.speedKmh(22.5f))
        assertEquals(0, Display.speedKmh(0f))
    }

    @Test
    fun the_tank_level_is_a_share_only_when_the_tank_size_is_known() {
        assertEquals(64, Display.fuelPercent(384f, 600f))
        assertEquals(100, Display.fuelPercent(601f, 600f))
        assertEquals(0, Display.fuelPercent(0f, 600f))
        assertNull(Display.fuelPercent(384f, null))
        assertNull(Display.fuelPercent(null, 600f))
        assertNull(Display.fuelPercent(384f, 0f))
        assertNull(Display.fuelPercent(Float.NaN, 600f))
    }

    @Test
    fun the_engine_speed_is_rounded_to_the_nearest_fifty() {
        assertEquals(1500, Display.engineRpm(1487f))
        assertEquals(1450, Display.engineRpm(1474f))
        assertEquals(0, Display.engineRpm(0f))
        assertNull(Display.engineRpm(null))
        assertNull(Display.engineRpm(Float.NaN))
        assertNull(Display.engineRpm(-1f))
    }

    @Test
    fun a_needle_stays_on_its_dial() {
        assertEquals(85f, Display.dialValue(85f, 120))
        assertEquals(120f, Display.dialValue(140f, 120))
        assertEquals(8f, Display.dialValue(-8f, 120), "in reverse, by how fast it is")
        assertEquals(0f, Display.dialValue(Float.NaN, 120))
    }

    @Test
    fun the_truck_is_over_the_limit_only_when_both_are_known_and_it_is_faster() {
        assertEquals(false, Display.isOverLimit(80, 80))
        assertTrue(Display.isOverLimit(81, 80))
        assertEquals(false, Display.isOverLimit(81, null))
        assertEquals(false, Display.isOverLimit(null, 80))
    }

    @Test
    fun north_is_up_within_a_degree_either_way_round() {
        assertTrue(Display.isNorth(0f))
        assertTrue(Display.isNorth(359.5f))
        assertTrue(Display.isNorth(-0.5f))
        assertEquals(false, Display.isNorth(2f))
        assertEquals(false, Display.isNorth(180f))
    }

    @Test
    fun a_rest_is_due_within_the_last_hour_of_game_time() {
        assertEquals(false, Display.restIsDue(60))
        assertTrue(Display.restIsDue(59))
        assertTrue(Display.restIsDue(0))
        assertTrue(Display.restIsDue(-15))
    }

    @Test
    fun a_rest_is_compared_with_the_way_to_the_destination() {
        val game = GameFigures(distanceM = 90_000f, timeS = 90 * 60f + 30f)
        assertEquals(29, Display.restSpareMinutes(game, 120))
        assertEquals(-31, Display.restSpareMinutes(game, 60))
        // Half a minute short is short, as for the trip warning.
        assertEquals(-1, Display.restSpareMinutes(game, 90))
        assertEquals(null, Display.restSpareMinutes(null, 120))
        assertEquals(null, Display.restSpareMinutes(game, null))
    }

    @Test
    fun the_fuel_is_compared_with_the_way_to_the_destination() {
        val game = GameFigures(distanceM = 90_500f, timeS = 3600f)
        assertEquals(29, Display.fuelSpareKm(game, 120f))
        // Half a kilometre short is short, as for the trip warning.
        assertEquals(-1, Display.fuelSpareKm(game, 90f))
        assertEquals(null, Display.fuelSpareKm(game, 0f))
        assertEquals(null, Display.fuelSpareKm(game, null))
        assertEquals(null, Display.fuelSpareKm(null, 120f))
    }

    @Test
    fun the_time_a_rest_is_due_is_a_minute_of_the_game_day() {
        assertEquals(9 * 60 + 30, Display.gameMinuteOfDay(3 * 1440L + 8 * 60, 90))
        assertEquals(30, Display.gameMinuteOfDay(1440L - 30, 60))
        assertEquals(600, Display.gameMinuteOfDay(600L, -15))
        assertEquals(null, Display.gameMinuteOfDay(null, 90))
    }

    @Test
    fun the_week_of_the_game_begins_on_a_monday() {
        assertEquals(1, Display.gameDayOfWeek(0))
        assertEquals(1, Display.gameDayOfWeek(1439))
        assertEquals(2, Display.gameDayOfWeek(1440))
        assertEquals(7, Display.gameDayOfWeek(7 * 1440L - 1))
        assertEquals(1, Display.gameDayOfWeek(7 * 1440L))
    }

    @Test
    fun following_zooms_out_with_speed_and_back_in_before_a_maneuver() {
        fun zoom(speed: Int?, toManeuver: Double? = null) = Display.followZoom(speed, toManeuver)
        assertEquals(Display.STREET_ZOOM, zoom(null), 1e-9)
        assertEquals(Display.STREET_ZOOM, zoom(30), 1e-9)
        assertEquals(16.4, zoom(60), 1e-9)
        assertEquals(Display.OPEN_ROAD_ZOOM, zoom(90), 1e-9)
        assertEquals(Display.OPEN_ROAD_ZOOM, zoom(140), 1e-9)
        assertEquals(16.4, zoom(-60), 1e-9, "reverse counts by how fast it is")
        assertEquals(Display.OPEN_ROAD_ZOOM, zoom(90, 600.0), 1e-9)
        assertEquals(16.4, zoom(90, 425.0), 1e-9)
        assertEquals(Display.STREET_ZOOM, zoom(90, 250.0), 1e-9)
        assertEquals(Display.STREET_ZOOM, zoom(90, 0.0), 1e-9)
        assertEquals(Display.OPEN_ROAD_ZOOM, zoom(90, Double.NaN), 1e-9)
    }

    @Test
    fun the_chosen_size_of_the_map_shifts_every_zoom_alike() {
        assertEquals(Display.STREET_ZOOM + 1, Display.followZoom(0, null, 200), 1e-9)
        assertEquals(Display.OPEN_ROAD_ZOOM + 1, Display.followZoom(90, null, 200), 1e-9)
        assertEquals(Display.OPEN_ROAD_ZOOM - 1, Display.followZoom(90, null, 50), 1e-9)
        assertEquals(Display.followZoom(60, null), Display.followZoom(60, null, 100), 1e-9)
    }

    @Test
    fun a_found_place_is_called_by_its_name_and_city() {
        assertEquals("Lyon", Display.placeLabel("Lyon", null))
        assertEquals("Stokes, Lyon", Display.placeLabel("Stokes", "Lyon"))
    }

    @Test
    fun a_way_to_a_stop_is_offered_when_fuel_is_low_or_a_rest_is_due() {
        assertEquals(emptyList(), Display.stopsToOffer(false, null, null))
        assertEquals(emptyList(), Display.stopsToOffer(false, 200, 60))
        assertEquals(listOf(StopKind.FUEL), Display.stopsToOffer(true, 200, null))
        assertEquals(listOf(StopKind.REST), Display.stopsToOffer(false, 59, null))
        assertEquals(listOf(StopKind.FUEL, StopKind.REST), Display.stopsToOffer(true, 500, 10))
    }
}
