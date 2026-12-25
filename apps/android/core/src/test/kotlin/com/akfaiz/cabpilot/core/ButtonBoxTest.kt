package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.ButtonLight
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

class ButtonBoxTest {
    private fun snapshot(vehicle: Vehicle, status: GameStatus = GameStatus.DRIVING) =
        TelemetrySnapshot(1, "s", 1, 0, status, GameKind.ETS2, vehicle, null, Navigation())

    private fun light(button: BoxButton, vehicle: Vehicle) = ButtonLight.of(button, snapshot(vehicle))

    @Test
    fun the_buttons_are_those_of_the_pc() {
        val shared = Fixtures.json("button-box.json").getValue("buttons").jsonArray.map { it.jsonObject.getValue("id").jsonPrimitive.content }
        assertEquals(shared, BoxButton.entries.map { it.key })
    }

    @Test
    fun the_order_the_driver_chose_survives_the_disk() {
        val chosen = listOf(BoxButton.HORN, BoxButton.CAMERA_2, BoxButton.ENGINE)
        assertEquals("horn,camera_2,engine", BoxButton.toKeys(chosen))
        assertEquals(chosen, BoxButton.fromKeys(BoxButton.toKeys(chosen)))
        assertEquals(emptyList(), BoxButton.fromKeys(BoxButton.toKeys(emptyList())))
        assertEquals(BoxButton.entries.toList(), BoxButton.fromKeys(BoxButton.toKeys(BoxButton.entries)))
    }

    @Test
    fun a_button_that_is_not_known_or_named_twice_is_left_out() {
        assertEquals(listOf(BoxButton.HORN, BoxButton.LIGHTS), BoxButton.fromKeys("horn,ejector_seat,lights,horn,"))
        assertEquals(emptyList(), BoxButton.fromKeys(null))
    }

    @Test
    fun a_new_box_has_twelve_buttons_each_once() {
        assertEquals(BoxButton.Defaults, AppSettings().buttonBox)
        assertEquals(12, BoxButton.Defaults.distinct().size)
    }

    @Test
    fun a_light_is_on_off_or_not_told_of() {
        assertNull(ButtonLight.of(BoxButton.BEACON, null))
        assertNull(light(BoxButton.BEACON, Vehicle()))
        assertEquals(ButtonLight(false), light(BoxButton.BEACON, Vehicle(beacon = false)))
        assertEquals(ButtonLight(true), light(BoxButton.BEACON, Vehicle(beacon = true)))
        assertNull(light(BoxButton.HORN, Vehicle(beacon = true)), "the game never tells of the horn")
    }

    @Test
    fun each_of_the_new_readings_lights_its_own_button() {
        val lit = Vehicle(engineOn = true, wipers = true, liftAxle = true, trailerLiftAxle = true, trailerConnected = true)
        assertEquals(
            listOf(BoxButton.ENGINE, BoxButton.LIFT_AXLE, BoxButton.TRAILER_LIFT_AXLE, BoxButton.TRAILER, BoxButton.WIPERS),
            BoxButton.entries.filter { light(it, lit)?.on == true },
        )
    }

    @Test
    fun the_lights_are_on_from_the_first_step_of_the_switch() {
        assertNull(light(BoxButton.LIGHTS, Vehicle()))
        assertEquals(ButtonLight(false), light(BoxButton.LIGHTS, Vehicle(parkingLights = false, lowBeam = false)))
        assertEquals(ButtonLight(true), light(BoxButton.LIGHTS, Vehicle(parkingLights = true, lowBeam = false)))
    }

    @Test
    fun one_of_the_three_gear_buttons_is_lit() {
        fun lit(gear: Int) = BoxButton.entries.filter { light(it, Vehicle(gear = gear))?.on == true }
        assertEquals(listOf(BoxButton.GEAR_REVERSE), lit(-2))
        assertEquals(listOf(BoxButton.GEAR_NEUTRAL), lit(0))
        assertEquals(listOf(BoxButton.GEAR_DRIVE), lit(7))
    }

    @Test
    fun a_blinker_is_steady_and_dark_for_the_hazard_lights() {
        val hazard = Vehicle(leftBlinker = false, hazardLights = true, leftBlinkerLit = true)
        assertEquals(ButtonLight(false), light(BoxButton.LEFT_BLINKER, hazard))
        assertEquals(ButtonLight(true), light(BoxButton.HAZARD_LIGHTS, hazard))
        assertEquals(ButtonLight(true), light(BoxButton.LEFT_BLINKER, Vehicle(leftBlinker = true, leftBlinkerLit = false)))
    }

    @Test
    fun the_retarder_tells_its_step() {
        assertEquals(ButtonLight(false), light(BoxButton.RETARDER_UP, Vehicle(retarderLevel = 0)))
        assertEquals(ButtonLight(true, 3), light(BoxButton.RETARDER_DOWN, Vehicle(retarderLevel = 3)))
        assertEquals(ButtonLight(true, 9), light(BoxButton.RETARDER_DOWN, Vehicle(retarderLevel = Long.MAX_VALUE)))
    }

    @Test
    fun the_cruise_control_holds_a_speed_or_does_not() {
        assertEquals(ButtonLight(false), light(BoxButton.CRUISE, Vehicle(cruiseControlMps = 0f)))
        assertEquals(ButtonLight(true), light(BoxButton.CRUISE, Vehicle(cruiseControlMps = 22f)))
    }

    @Test
    fun pause_is_lit_while_the_game_is_paused() {
        assertEquals(ButtonLight(true), ButtonLight.of(BoxButton.PAUSE, snapshot(Vehicle(), GameStatus.PAUSED)))
        assertEquals(ButtonLight(false), ButtonLight.of(BoxButton.PAUSE, snapshot(Vehicle())))
        assertNull(ButtonLight.of(BoxButton.PAUSE, snapshot(Vehicle(), GameStatus.STALE)))
    }
}
