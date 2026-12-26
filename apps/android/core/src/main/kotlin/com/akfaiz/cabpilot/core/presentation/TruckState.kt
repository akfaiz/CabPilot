package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.CoachJob
import com.akfaiz.cabpilot.core.domain.Damage
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.Vehicle
import kotlin.math.roundToInt

/** A lamp of the dashboard that says something is on or wrong. */
enum class Lamp {
    PARKING_BRAKE,
    AIR_PRESSURE,
    BRAKES_LOCKED,
    OIL_PRESSURE,
    WATER_TEMPERATURE,
    BATTERY,
    ADBLUE,
    ;

    companion object {
        /** Those that are lit, in the order above; one the game does not tell of is not lit. */
        fun lit(vehicle: Vehicle?): List<Lamp> = entries.filter { vehicle?.tells(it) == true }

        /** Those with a place on the dashboard, lit or not: all the game tells of. The brakes that locked take the place of the air that ran out. */
        fun onDashboard(vehicle: Vehicle?): List<Lamp> {
            val instead = if (vehicle?.airPressureEmergency == true) AIR_PRESSURE else BRAKES_LOCKED
            return entries.filter { it != instead && vehicle?.tells(it) != null }
        }

        private fun Vehicle.tells(lamp: Lamp): Boolean? = when (lamp) {
            PARKING_BRAKE -> parkingBrake
            AIR_PRESSURE -> airPressureWarning
            BRAKES_LOCKED -> airPressureEmergency
            OIL_PRESSURE -> oilPressureWarning
            WATER_TEMPERATURE -> waterTemperatureWarning
            BATTERY -> batteryVoltageWarning
            ADBLUE -> adblueWarning
        }
    }
}

/** A blinker: [on] as long as it works, and [lit] in each of its flashes. */
data class Blinker(val on: Boolean, val lit: Boolean) {
    companion object {
        /** Null where the game tells nothing of it. One whose flashes it does not tell is lit as long as it is on. */
        internal fun of(switched: Boolean?, hazard: Boolean?, lit: Boolean?): Blinker? {
            if (switched == null && hazard == null && lit == null) return null
            val on = switched == true || hazard == true || lit == true
            return Blinker(on, lit ?: on)
        }
    }
}

/** The lights and brakes the driver works; null is what the game does not tell. */
data class Signals(
    val left: Blinker? = null,
    val right: Blinker? = null,
    val hazard: Boolean = false,
    val highBeam: Boolean? = null,
    val parkingLights: Boolean? = null,
    val lowBeam: Boolean? = null,
    val beacon: Boolean? = null,
    val differentialLock: Boolean? = null,
    val liftAxle: Boolean? = null,
    val engineBrake: Boolean? = null,
    /** The step the retarder is at; 0 is off. */
    val retarder: Int? = null,
) {
    /** Whether there is a brake of these two to tell of, on or not. */
    val tellsBrakes: Boolean get() = engineBrake != null || retarder != null
    val braking: Boolean get() = engineBrake == true || (retarder ?: 0) > 0

    companion object {
        /** No truck has as many steps: a figure of one digit is all there is room for. */
        private const val MOST_STEPS = 9L

        fun of(vehicle: Vehicle?): Signals = if (vehicle == null) Signals() else Signals(
            left = Blinker.of(vehicle.leftBlinker, vehicle.hazardLights, vehicle.leftBlinkerLit),
            right = Blinker.of(vehicle.rightBlinker, vehicle.hazardLights, vehicle.rightBlinkerLit),
            hazard = vehicle.hazardLights == true,
            highBeam = vehicle.highBeam,
            parkingLights = vehicle.parkingLights,
            lowBeam = vehicle.lowBeam,
            beacon = vehicle.beacon,
            differentialLock = vehicle.differentialLock,
            liftAxle = vehicle.liftAxleIndicator,
            engineBrake = vehicle.engineBrake,
            retarder = vehicle.retarderLevel?.coerceIn(0, MOST_STEPS)?.toInt(),
        )
    }
}

enum class DamagePart { ENGINE, TRANSMISSION, CABIN, CHASSIS, WHEELS, TRAILER, CARGO }

/** The damage of each part the game tells of, in percent. */
data class DamageFigures(val parts: List<Pair<DamagePart, Int>>) {
    val worst: Int get() = parts.maxOf { it.second }

    val high: Boolean get() = worst >= HIGH_PERCENT

    companion object {
        /** From here a part is marked as worth a visit to a service. The game names no such figure. */
        const val HIGH_PERCENT = 20

        /** Null while nothing is damaged by a whole percent, so that a sound truck says nothing. */
        fun of(damage: Damage?): DamageFigures? {
            if (damage == null) return null
            val parts = DamagePart.entries.mapNotNull { part ->
                val share = when (part) {
                    DamagePart.ENGINE -> damage.engine
                    DamagePart.TRANSMISSION -> damage.transmission
                    DamagePart.CABIN -> damage.cabin
                    DamagePart.CHASSIS -> damage.chassis
                    DamagePart.WHEELS -> damage.wheels
                    DamagePart.TRAILER -> damage.trailer
                    DamagePart.CARGO -> damage.cargo
                }
                share?.takeIf { it.isFinite() }?.let { part to (it.coerceIn(0f, 1f) * 100).roundToInt() }
            }
            return DamageFigures(parts).takeIf { parts.any { (_, percent) -> percent > 0 } }
        }
    }
}

/** What the job is, as far as the PC can read it. */
data class JobFigures(
    val cargo: String?,
    val massKg: Int?,
    val from: String?,
    val to: String?,
    /** Game minutes until the delivery is due; at or under zero it is late. */
    val dueInMinutes: Long?,
    val income: Long?,
    val distanceKm: Int?,
    /** The load, or the passengers of a coach's first stop, are still to be picked up. */
    val toPickUp: Boolean,
    /** Null for any job but a coach's. */
    val coach: CoachFigures? = null,
) {
    val late: Boolean get() = dueInMinutes != null && dueInMinutes <= 0

    companion object {
        /** Null with no job: none that names a load, a destination or a coach's stops. */
        fun of(job: JobPlaces?, gameTimeMinutes: Long?, passengerSatisfaction: Float? = null): JobFigures? {
            if (job == null || (job.cargo == null && !job.hasDestination && job.coach == null)) return null
            // A PC that sends no names still sends the ids.
            fun place(company: String?, city: String?) = listOfNotNull(company, city).joinToString().ifEmpty { null }
            val due = job.deliveryTimeMinutes
            return JobFigures(
                cargo = job.cargo,
                massKg = job.cargoMassKg,
                from = place(job.sourceCompanyName ?: job.sourceCompany, job.sourceCityName ?: job.sourceCity),
                to = place(job.destinationCompanyName ?: job.destinationCompany, job.destinationCityName ?: job.destinationCity),
                dueInMinutes = if (due != null && gameTimeMinutes != null) due - gameTimeMinutes else null,
                income = job.income,
                distanceKm = job.plannedDistanceKm,
                toPickUp = job.cargoLoaded == false,
                coach = job.coach?.let { CoachFigures.of(it, gameTimeMinutes, passengerSatisfaction) },
            )
        }
    }
}

/** What there is to say of a coach job beside what any job has. */
data class CoachFigures(
    val stops: List<Stop>,
    /** Passengers on the coach, as planned; null when the PC tells of none. */
    val onBoard: Int?,
    /** Game minutes until the coach is to leave its first stop; null once it has. */
    val departsInMinutes: Long?,
    val satisfactionPercent: Int?,
) {
    /** The name of the stop being driven to; null when all are made or it has none. */
    val nextStop: String? get() = stops.firstOrNull { it.place == Place.NEXT }?.name

    data class Stop(val name: String?, val place: Place, val boarding: Int?, val leaving: Int?)

    /** Where a stop is on the way: left behind, the one being driven to, or after that. */
    enum class Place { MADE, NEXT, LATER }

    companion object {
        fun of(job: CoachJob, gameTimeMinutes: Long?, satisfaction: Float?): CoachFigures {
            val stops = job.stops.mapIndexed { i, stop ->
                val place = if (i < job.next) Place.MADE else if (i == job.next) Place.NEXT else Place.LATER
                Stop(stop.name ?: stop.id, place, stop.boarding, stop.leaving)
            }
            // Those of the stop being driven to get off once the coach is there.
            val made = job.stops.take(job.next.coerceAtLeast(0))
            val left = made + listOfNotNull(job.stops.getOrNull(job.next)?.takeIf { it.arrivedMinutes != null })
            val told = job.stops.any { it.boarding != null }
            val departs = job.stops.firstOrNull()?.departurePlannedMinutes?.takeIf { job.next == 0 }
            return CoachFigures(
                stops = stops,
                onBoard = if (told) (made.sumOf { it.boarding ?: 0 } - left.sumOf { it.leaving ?: 0 }).coerceAtLeast(0) else null,
                departsInMinutes = if (departs != null && gameTimeMinutes != null) departs - gameTimeMinutes else null,
                satisfactionPercent = satisfaction?.takeIf { it.isFinite() }?.let { (it.coerceIn(0f, 1f) * 100).roundToInt() },
            )
        }
    }
}

/** An amount in the game's own currency. */
fun money(amount: Long, game: GameKind): String {
    val figure = "%,d".format(amount)
    return when (game) {
        GameKind.ETS2 -> "€$figure"
        GameKind.ATS -> "$$figure"
        GameKind.UNKNOWN -> figure
    }
}

/**
 * Tells the events that happen while this is watching from those that were there already: the PC keeps sending the last
 * of each, so only one numbered after all seen before is news. Another session, or none for a while, starts over.
 */
class EventNotices {
    private var session: String? = null
    private var seen = 0L

    /** The events that are news, oldest first. [sessionId] is null while there is no live connection. */
    fun see(sessionId: String?, events: List<GameEvent>): List<GameEvent> {
        val last = events.maxOfOrNull { it.sequence } ?: 0L
        if (sessionId == null || sessionId != session) {
            session = sessionId
            seen = last
            return emptyList()
        }
        val news = events.filter { it.sequence > seen && it.kind != GameEventKind.UNKNOWN }.sortedBy { it.sequence }
        seen = maxOf(seen, last)
        return news
    }
}
