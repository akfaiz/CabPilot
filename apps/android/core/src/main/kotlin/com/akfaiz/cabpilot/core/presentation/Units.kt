package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.UnitSystem
import kotlin.math.roundToInt

// The wire is metric (and SI); these turn its figures into the ones the driver reads.

private const val MILES_PER_KM = 0.621371f
private const val GALLONS_PER_LITER = 0.264172f
private const val POUNDS_PER_KG = 2.204623f
private const val FEET_PER_METER = 3.28084f
private const val KPA_PER_PSI = 6.894757f
private const val KPA_PER_BAR = 100f

/** Speed as shown: km/h or mph. */
fun Display.speed(mps: Float, units: UnitSystem): Int =
    if (units == UnitSystem.IMPERIAL) (mps * 3.6f * MILES_PER_KM).roundToInt() else speedKmh(mps)

/** The same speed before it is rounded, for what moves with it. */
fun Display.exactSpeed(mps: Float, units: UnitSystem): Float = mps * 3.6f * if (units == UnitSystem.IMPERIAL) MILES_PER_KM else 1f

/** A length of whole kilometres as shown: km or miles. */
fun Display.roadLength(km: Int, units: UnitSystem): Int =
    if (units == UnitSystem.IMPERIAL) (km * MILES_PER_KM).roundToInt() else km

/** A volume as shown: liters or US gallons. */
fun Display.volume(liters: Int, units: UnitSystem): Int =
    if (units == UnitSystem.IMPERIAL) (liters * GALLONS_PER_LITER).roundToInt() else liters

/** A temperature as shown: degrees Celsius or Fahrenheit. */
fun Display.temperature(celsius: Float, units: UnitSystem): Int =
    (if (units == UnitSystem.IMPERIAL) celsius * 9f / 5f + 32f else celsius).roundToInt()

/** A pressure as shown: bar or pounds per square inch. */
fun Display.pressure(kpa: Float, units: UnitSystem): Float = kpa / (if (units == UnitSystem.IMPERIAL) KPA_PER_PSI else KPA_PER_BAR)

/** US miles per gallon for a consumption in liters per 100 km, which is above zero. */
fun Display.milesPerGallon(litersPer100Km: Float): Float = 100f * MILES_PER_KM / (litersPer100Km * GALLONS_PER_LITER)

/** US gallons per 100 miles, how what is used beside the fuel (AdBlue) is told. */
fun Display.gallonsPer100Miles(litersPer100Km: Float): Float = litersPer100Km * GALLONS_PER_LITER / MILES_PER_KM

/** A figure per kilometer, told per mile. */
fun Display.perMile(perKm: Float): Float = perKm / MILES_PER_KM

fun Display.pounds(kg: Int): Int = (kg * POUNDS_PER_KG).roundToInt()

/**
 * A spoken cue's distance in feet, to the nearest hundred; null when it is far enough to be said as half a mile. The
 * cues are at most about half a mile.
 */
fun Display.spokenFeet(meters: Int): Int? {
    val feet = meters * FEET_PER_METER
    return if (feet >= 2000f) null else (feet / 100f).roundToInt() * 100
}
