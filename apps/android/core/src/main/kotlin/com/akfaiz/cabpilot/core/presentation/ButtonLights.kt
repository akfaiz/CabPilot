package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot

/** Whether what a button works is on, and the [step] it is at where it has steps. */
data class ButtonLight(val on: Boolean, val step: Int? = null) {
    companion object {
        /** Null where the game does not tell: the button then has no light, which is not the same as one that is off. */
        fun of(button: BoxButton, snapshot: TelemetrySnapshot?): ButtonLight? {
            val truck = snapshot?.vehicle ?: return null
            val on: Boolean? = when (button) {
                BoxButton.ENGINE -> truck.engineOn
                BoxButton.GEAR_NEUTRAL -> truck.gear?.let { it == 0 }
                BoxButton.GEAR_DRIVE -> truck.gear?.let { it > 0 }
                BoxButton.GEAR_REVERSE -> truck.gear?.let { it < 0 }
                BoxButton.LIGHTS -> either(truck.parkingLights, truck.lowBeam)
                BoxButton.HIGH_BEAM -> truck.highBeam
                BoxButton.LEFT_BLINKER -> truck.leftBlinker
                BoxButton.RIGHT_BLINKER -> truck.rightBlinker
                BoxButton.HAZARD_LIGHTS -> truck.hazardLights
                BoxButton.BEACON -> truck.beacon
                BoxButton.PARKING_BRAKE -> truck.parkingBrake
                BoxButton.ENGINE_BRAKE, BoxButton.ENGINE_BRAKE_TOGGLE -> truck.engineBrake
                BoxButton.RETARDER_UP, BoxButton.RETARDER_DOWN -> {
                    val step = truck.retarderLevel ?: return null
                    return ButtonLight(step > 0, step.coerceIn(0, MOST_STEPS).toInt().takeIf { it > 0 })
                }
                BoxButton.CRUISE -> truck.cruiseControlMps?.let { it > 0f }
                BoxButton.DIFFERENTIAL_LOCK -> truck.differentialLock
                BoxButton.LIFT_AXLE -> truck.liftAxle
                BoxButton.TRAILER_LIFT_AXLE -> truck.trailerLiftAxle
                BoxButton.TRAILER -> truck.trailerConnected
                BoxButton.WIPERS -> truck.wipers
                BoxButton.PAUSE -> when (snapshot.gameStatus) {
                    GameStatus.PAUSED -> true
                    GameStatus.DRIVING -> false
                    else -> null
                }
                else -> null
            }
            return on?.let { ButtonLight(it) }
        }

        private fun either(first: Boolean?, second: Boolean?): Boolean? =
            if (first == null && second == null) null else first == true || second == true

        /** No truck has as many: a figure of one digit is all there is room for. */
        private const val MOST_STEPS = 9L
    }
}
