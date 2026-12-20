package com.akfaiz.cabpilot.core.presentation

import kotlin.math.floor
import kotlin.math.roundToInt

/** Pure presentation helpers, kept out of the UI so they are tested. */
object Display {
    /** See [com.akfaiz.cabpilot.core.domain.compassBearingDegrees]. */
    fun compassBearingDegrees(headingRad: Double): Double = com.akfaiz.cabpilot.core.domain.compassBearingDegrees(headingRad)

    private val points = listOf("N", "NE", "E", "SE", "S", "SW", "W", "NW")

    fun compassPoint(bearingDegrees: Double): String {
        val index = floor(((bearingDegrees % 360.0) + 360.0) % 360.0 / 45.0 + 0.5).toInt() % 8
        return points[index]
    }

    fun speedKmh(mps: Float): Int = (mps * 3.6f).roundToInt()

    /** `R1`, `N`, `1`..; reverse gears are negative in the protocol. */
    fun gearLabel(gear: Int?): String = when {
        gear == null -> "–"
        gear < 0 -> "R${-gear}"
        gear == 0 -> "N"
        else -> gear.toString()
    }

}
