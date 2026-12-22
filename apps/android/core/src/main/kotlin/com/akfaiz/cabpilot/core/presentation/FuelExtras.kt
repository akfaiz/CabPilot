package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.Vehicle
import kotlin.math.roundToInt

/** What the fuel's details show beyond the readings, in the units shown; null is what the game does not say. */
data class FuelExtras(
    val litersPer100Km: Float? = null,
    /** The share of the tank below which the game warns, between 0 and 1. */
    val warningShare: Float? = null,
    /** Null where the truck has no AdBlue, as in American Truck Simulator. */
    val adblue: AdBlue? = null,
) {
    data class AdBlue(val liters: Int, val capacityLiters: Int?, val percent: Int?, val low: Boolean, val litersPer100Km: Float?)

    companion object {
        fun of(vehicle: Vehicle?): FuelExtras {
            if (vehicle == null) return FuelExtras()
            val capacity = vehicle.adblueCapacityLiters?.takeIf { it.isFinite() && it > 0f }
            // A truck with no tank for it may still report an empty one.
            val liters = vehicle.adblueLiters?.takeIf { it.isFinite() && it >= 0f && (capacity != null || it > 0f) }
            return FuelExtras(
                litersPer100Km = per100Km(vehicle.fuelConsumptionLitersPerKm),
                warningShare = vehicle.fuelWarningFactor?.takeIf { it > 0f && it < 1f },
                adblue = liters?.let {
                    AdBlue(
                        liters = it.roundToInt(),
                        capacityLiters = capacity?.roundToInt(),
                        percent = Display.fuelPercent(it, capacity),
                        low = vehicle.adblueWarning == true,
                        litersPer100Km = per100Km(vehicle.adblueConsumptionLitersPerKm),
                    )
                },
            )
        }

        private fun per100Km(litersPerKm: Float?): Float? = litersPerKm?.takeIf { it.isFinite() && it > 0f }?.let { it * 100f }
    }
}
