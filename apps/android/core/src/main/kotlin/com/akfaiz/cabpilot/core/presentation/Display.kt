package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.MapZoom
import com.akfaiz.cabpilot.core.domain.StopKind
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.log2
import kotlin.math.roundToInt

/** Why the truck will not get to the job's destination as it is going. */
enum class TripWarning { DEADLINE, SLEEP, FUEL }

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

    /** The zoom that follows the truck in town, when it stands and before a maneuver. */
    const val STREET_ZOOM = 17.0

    /** The zoom at speed on the open road: further out, so more of the road ahead shows. */
    const val OPEN_ROAD_ZOOM = 15.8

    /**
     * How close the map follows the truck: the street up to 30 km/h, then further out up to 90 km/h, and back to
     * the street as the next maneuver comes (from 600 m on, fully there at 250 m). Either figure may be unknown;
     * the speed may be negative, in reverse. All of it is drawn at [percent] of its size, as the driver chose.
     */
    fun followZoom(speedKmh: Int?, toManeuverM: Double?, percent: Int = MapZoom.DEFAULT): Double {
        val fast = ((abs(speedKmh ?: 0) - 30) / 60.0).coerceIn(0.0, 1.0)
        val near = if (toManeuverM == null || !toManeuverM.isFinite()) 0.0 else ((600.0 - toManeuverM) / 350.0).coerceIn(0.0, 1.0)
        // A zoom level more is twice the size.
        return STREET_ZOOM - (STREET_ZOOM - OPEN_ROAD_ZOOM) * fast * (1.0 - near) + log2(percent / 100.0)
    }

    /** Whether a camera turned [bearingDegrees] has north at the top, give or take a degree. */
    fun isNorth(bearingDegrees: Float): Boolean = abs((bearingDegrees % 360f + 540f) % 360f - 180f) < 1f

    /** Whether the truck is faster than the road allows, both as shown in the same unit; false when either is not known. */
    fun isOverLimit(speed: Int?, limit: Int?): Boolean = speed != null && limit != null && speed > limit

    /** What a picked search result is called as a destination: "Stokes, Lyon", or a city's own name. */
    fun placeLabel(name: String, city: String?): String = if (city == null) name else "$name, $city"

    /** What to offer a way to: fuel while the game warns, a rest within the hour of sleep or break. */
    fun stopsToOffer(lowFuel: Boolean, sleepMinutes: Int?, breakMinutes: Int?): List<StopKind> = listOfNotNull(
        StopKind.FUEL.takeIf { lowFuel },
        StopKind.REST.takeIf { listOfNotNull(sleepMinutes, breakMinutes).any(::restIsDue) },
    )

    /**
     * What stands between the truck and the job's destination, by the game's own figures to it ([game]). Silent
     * wherever the game does not say, and about everything while there are no figures. A ferry or train counts for the
     * deadline only: it takes no fuel, and the driver rests aboard.
     */
    fun tripWarnings(game: GameFigures?, gameTimeMinutes: Long?, deliveryTimeMinutes: Long?, sleepMinutes: Int?, fuelRangeKm: Float?): List<TripWarning> {
        if (game == null) return emptyList()
        val minutes = game.timeS / 60.0
        val road = game.road
        return listOfNotNull(
            TripWarning.DEADLINE.takeIf { gameTimeMinutes != null && deliveryTimeMinutes != null && gameTimeMinutes + minutes > deliveryTimeMinutes },
            TripWarning.SLEEP.takeIf { sleepMinutes != null && road != null && road.timeS / 60.0 > sleepMinutes },
            TripWarning.FUEL.takeIf { fuelRangeKm != null && fuelRangeKm > 0f && road != null && road.distanceM / 1000f > fuelRangeKm },
        )
    }

    /**
     * How long before a rest is due the truck reaches the job's destination, by the game's own figures to it without
     * ferries and trains; below zero when it is due on the way. Null while either is not known.
     */
    fun restSpareMinutes(game: GameFigures?, minutes: Int?): Int? {
        val road = game?.road
        if (road == null || minutes == null) return null
        return floor(minutes - road.timeS / 60.0).toInt()
    }

    /**
     * How far past the job's destination the fuel still goes, by the game's own figures without ferries and trains;
     * below zero when it runs out on the way, as the trip warning says. Null while either is not known.
     */
    fun fuelSpareKm(game: GameFigures?, rangeKm: Float?): Int? {
        val road = game?.road
        if (road == null || rangeKm == null || !rangeKm.isFinite() || rangeKm <= 0f) return null
        return floor(rangeKm - road.distanceM / 1000f).toInt()
    }

    /**
     * The minute of the day, on the game's clock, [inMinutes] from now; a time already up is now. Null while the game
     * does not tell its clock. The game counts its clock in minutes from 00:00 of its first day.
     */
    fun gameMinuteOfDay(gameTimeMinutes: Long?, inMinutes: Int): Int? =
        gameTimeMinutes?.let { (it + inMinutes.coerceAtLeast(0)).mod(MINUTES_PER_DAY) }

    /**
     * The day of the week on the game's clock at [gameMinutes], 1 for Monday to 7 for Sunday. ASSUMPTION: its first day is a
     * Monday, as the game's own clock shows it.
     */
    fun gameDayOfWeek(gameMinutes: Long): Int = gameMinutes.floorDiv(MINUTES_PER_DAY.toLong()).mod(7) + 1

    private const val MINUTES_PER_DAY = 24 * 60

    /** How full the tank is, 0 to 100; null when either figure is missing or the tank size cannot be. */
    fun fuelPercent(liters: Float?, capacity: Float?): Int? {
        if (liters == null || capacity == null || !liters.isFinite() || !capacity.isFinite() || capacity <= 0f) return null
        return (liters / capacity * 100f).roundToInt().coerceIn(0, 100)
    }

    /** The engine speed to the nearest 50, so its last digits can be read; null for a figure that cannot be. */
    fun engineRpm(rpm: Float?): Int? = rpm?.takeIf { it.isFinite() && it >= 0f }?.let { (it / 50f).roundToInt() * 50 }

    /** Where a needle stands for [value] on a dial from 0 to [max]: on the end mark past it, and in reverse by how fast it is. */
    fun dialValue(value: Float, max: Int): Float = if (value.isFinite()) abs(value).coerceAtMost(max.toFloat()) else 0f

    /** Whether the rest is close enough to say so: under one hour of game time. */
    fun restIsDue(minutes: Int): Boolean = minutes < 60

    /** `R1`, `N`, `1`..; reverse gears are negative in the protocol. */
    fun gearLabel(gear: Int?): String = when {
        gear == null -> "–"
        gear < 0 -> "R${-gear}"
        gear == 0 -> "N"
        else -> gear.toString()
    }

}
