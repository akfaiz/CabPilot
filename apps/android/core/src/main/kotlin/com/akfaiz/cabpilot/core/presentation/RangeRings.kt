package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.EARTH_RADIUS_M
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.LonLat
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.WORLD_SPAN_M
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.tan

/** A ring ahead of the truck, this many game meters from it, with the [words] that say so. */
data class RangeRing(val radiusM: Double, val words: String)

/** Two arcs ahead of the truck on the map of the cockpit dashboard, at round distances: how far away what is on the road there is. */
object RangeRings {
    /** How far the arcs reach to each side of where the truck is headed, and where on them their distance stands. */
    private const val REACH_DEGREES = 68
    private const val STEP_DEGREES = 4
    private const val LABEL_DEGREES = 62.0

    /** The farther ring is no farther from the truck than this on the screen, seen from straight above. */
    private const val FARTHEST_DP = 175.0

    /** MapLibre's world is this wide at zoom 0. */
    private const val TILE_DP = 512.0

    private const val FOOT_M = 0.3048
    private const val MILE_M = 1609.344
    private val Metric = listOf(20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0)
    private val Imperial = listOf(50.0, 100.0, 200.0, 500.0, 1_000.0).map { it * FOOT_M } + listOf(0.5, 1.0, 2.0).map { it * MILE_M }

    /** How far the two rings are on a map this close, the nearer first: the farthest round distances that have room. */
    fun radii(zoom: Double, units: UnitSystem): List<Double> {
        val distances = if (units == UnitSystem.IMPERIAL) Imperial else Metric
        val room = FARTHEST_DP * WORLD_SPAN_M / (TILE_DP * 2.0.pow(zoom))
        val farther = distances.indexOfLast { it <= room }.coerceAtLeast(1)
        return listOf(distances[farther - 1], distances[farther])
    }

    /** The arc from left to right. */
    fun arc(truck: LiveMarker, radiusM: Double): List<LonLat> =
        (-REACH_DEGREES..REACH_DEGREES step STEP_DEGREES).map { place(truck, radiusM, it.toDouble()) }

    /** Where the distance is written: on the arc, near its right end. */
    fun label(truck: LiveMarker, radiusM: Double): LonLat = place(truck, radiusM, LABEL_DEGREES)

    /** The place [radiusM] from the [truck] and [offDegrees] to the right of where it is headed. A game meter is a meter on the Mercator plane. */
    private fun place(truck: LiveMarker, radiusM: Double, offDegrees: Double): LonLat {
        val angle = Math.toRadians(truck.bearingDegrees + offDegrees)
        val north = EARTH_RADIUS_M * ln(tan(PI / 4 + Math.toRadians(truck.lat) / 2)) + radiusM * cos(angle)
        return LonLat(
            lon = truck.lon + Math.toDegrees(radiusM * sin(angle) / EARTH_RADIUS_M),
            lat = Math.toDegrees(2 * atan(exp(north / EARTH_RADIUS_M)) - PI / 2),
        )
    }
}
