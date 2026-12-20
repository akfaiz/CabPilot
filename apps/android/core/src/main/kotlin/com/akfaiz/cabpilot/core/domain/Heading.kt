package com.akfaiz.cabpilot.core.domain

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
