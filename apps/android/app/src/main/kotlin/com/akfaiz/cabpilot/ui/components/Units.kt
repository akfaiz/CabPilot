package com.akfaiz.cabpilot.ui.components

import androidx.compose.runtime.staticCompositionLocalOf
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.UnitSystem

/** The units the figures on the screen are in. The map screen provides it; [Readings] are already in them. */
val LocalUnits = staticCompositionLocalOf { UnitSystem.METRIC }

/** The words that differ between the two systems. */
internal val UnitSystem.speedWord: Int get() = if (this == UnitSystem.IMPERIAL) R.string.unit_mph else R.string.unit_kmh
internal val UnitSystem.speedDescription: Int
    get() = if (this == UnitSystem.IMPERIAL) R.string.map_speed_description_mph else R.string.map_speed_description
internal val UnitSystem.speedOverDescription: Int
    get() = if (this == UnitSystem.IMPERIAL) R.string.map_speed_over_description_mph else R.string.map_speed_over_description
internal val UnitSystem.cruiseDescription: Int
    get() = if (this == UnitSystem.IMPERIAL) R.string.map_cruise_description_mph else R.string.map_cruise_description
internal val UnitSystem.longDistance: Int get() = if (this == UnitSystem.IMPERIAL) R.string.nav_distance_mi else R.string.nav_distance_km
internal val UnitSystem.shortDistance: Int get() = if (this == UnitSystem.IMPERIAL) R.string.nav_distance_ft else R.string.nav_distance_m
internal val UnitSystem.volume: Int get() = if (this == UnitSystem.IMPERIAL) R.string.fuel_gallons else R.string.fuel_liters
internal val UnitSystem.volumeOf: Int get() = if (this == UnitSystem.IMPERIAL) R.string.fuel_detail_of_gallons else R.string.fuel_detail_of
internal val UnitSystem.coolant: Int get() = if (this == UnitSystem.IMPERIAL) R.string.coolant_degrees_f else R.string.coolant_degrees
internal val UnitSystem.coolantDescription: Int
    get() = if (this == UnitSystem.IMPERIAL) R.string.map_coolant_description_f else R.string.map_coolant_description

/** The speed dials' last figure: no truck is near 100 mph, and 120 km/h is a truck's range. */
internal val UnitSystem.speedDialMax: Int get() = if (this == UnitSystem.IMPERIAL) 100 else 120
