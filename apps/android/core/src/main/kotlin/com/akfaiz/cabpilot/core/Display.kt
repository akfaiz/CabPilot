package com.akfaiz.cabpilot.core

import kotlin.math.floor
import kotlin.math.roundToInt

/** Pure presentation helpers, kept out of the UI so they are tested. */
object Display {
    /**
     * The protocol's `headingRad` is counterclockwise from north (0 north, pi/2 west). People read
     * a compass clockwise (90 east), so this converts. Result is in [0, 360).
     */
    fun compassBearingDegrees(headingRad: Double): Double {
        val counterclockwise = Math.toDegrees(headingRad)
        val clockwise = (360.0 - counterclockwise) % 360.0
        val wrapped = if (clockwise < 0) clockwise + 360.0 else clockwise
        // Avoid 360.0 appearing from floating point error just below zero.
        return if (wrapped >= 360.0) 0.0 else wrapped
    }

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
