package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.Serializable

@Serializable(with = GameStatusSerializer::class)
enum class GameStatus(val wire: String) {
    DISCONNECTED("disconnected"),
    STALE("stale"),
    PAUSED("paused"),
    DRIVING("driving"),
    UNKNOWN("unknown"),
}

object GameStatusSerializer : FallbackEnumSerializer<GameStatus>(
    "GameStatus", GameStatus.entries, { it.wire }, GameStatus.UNKNOWN,
)

@Serializable(with = GameKindSerializer::class)
enum class GameKind(val wire: String) {
    ETS2("ets2"),
    ATS("ats"),
    UNKNOWN("unknown"),
}

object GameKindSerializer : FallbackEnumSerializer<GameKind>(
    "GameKind", GameKind.entries, { it.wire }, GameKind.UNKNOWN,
)

@Serializable
data class GameStatusReport(val status: GameStatus, val game: GameKind, val sessionId: String)

@Serializable
data class Vehicle(
    /**
     * One of the game's electric trucks: the fuel figures are then of its battery, in kWh where they say liters.
     * Absent while the game does not name the truck.
     */
    val electric: Boolean? = null,
    val speedMps: Float? = null,
    val engineRpm: Float? = null,
    /** Negative is reverse, 0 is neutral. */
    val gear: Int? = null,
    val fuelLiters: Float? = null,
    /** What the tank holds. */
    val fuelCapacityLiters: Float? = null,
    /** The game's estimate of how far the fuel in the tank goes. */
    val fuelRangeKm: Float? = null,
    /** The game's low fuel warning. */
    val fuelWarning: Boolean? = null,
    /** The game's average consumption. */
    val fuelConsumptionLitersPerKm: Float? = null,
    /** The share of the tank below which the game warns. */
    val fuelWarningFactor: Float? = null,
    val adblueLiters: Float? = null,
    val adblueCapacityLiters: Float? = null,
    /** The game's low AdBlue warning. */
    val adblueWarning: Boolean? = null,
    val adblueConsumptionLitersPerKm: Float? = null,
    /** The dashboard's lamps, lit or not. */
    val parkingBrake: Boolean? = null,
    val airPressureWarning: Boolean? = null,
    /** The brakes are on because the air ran out. */
    val airPressureEmergency: Boolean? = null,
    val oilPressureWarning: Boolean? = null,
    val waterTemperatureWarning: Boolean? = null,
    val batteryVoltageWarning: Boolean? = null,
    /** The coolant's temperature, in degrees Celsius. */
    val waterTemperatureC: Float? = null,
    /** Above this the game warns of the coolant's temperature. */
    val waterTemperatureWarningC: Float? = null,
    /** The air in the brakes' tank. */
    val airPressureKpa: Float? = null,
    /** Below this the game warns of the air; so for the oil and the battery. */
    val airPressureWarningKpa: Float? = null,
    val oilPressureKpa: Float? = null,
    val oilPressureWarningKpa: Float? = null,
    val batteryVolts: Float? = null,
    val batteryWarningVolts: Float? = null,
    /** The driver has this blinker on: true between the flashes too, and nothing of the hazard lights. */
    val leftBlinker: Boolean? = null,
    val rightBlinker: Boolean? = null,
    val hazardLights: Boolean? = null,
    /** The lamp of this blinker is lit now: it flashes, for the hazard lights too. */
    val leftBlinkerLit: Boolean? = null,
    val rightBlinkerLit: Boolean? = null,
    val highBeam: Boolean? = null,
    val parkingLights: Boolean? = null,
    val lowBeam: Boolean? = null,
    val beacon: Boolean? = null,
    val differentialLock: Boolean? = null,
    /** The lamp of the truck's lift axle is lit. */
    val liftAxleIndicator: Boolean? = null,
    /** The driver has the lift axle up; the lamp may lag behind the switch. */
    val liftAxle: Boolean? = null,
    val trailerLiftAxle: Boolean? = null,
    val trailerConnected: Boolean? = null,
    val engineOn: Boolean? = null,
    val wipers: Boolean? = null,
    val engineBrake: Boolean? = null,
    /** The step the retarder is at; 0 is off. */
    val retarderLevel: Long? = null,
    /** In-game minutes until the driver has to rest. */
    val restStopMinutes: Int? = null,
    /** In-game minutes until the next mandatory break. */
    val mandatoryBreakMinutes: Int? = null,
    /** The game's own figure; it is not the distance between positions. */
    val odometerKm: Float? = null,
    val cruiseControlMps: Float? = null,
)

/**
 * World position in metres (x east, y up, z south). [headingRad] is in [0, 2 pi), counterclockwise
 * from north: 0 north, pi/2 west, pi south, 3 pi/2 east. Direction of travel is
 * (east, south) = (-sin h, -cos h).
 */
@Serializable
data class Position(
    val x: Double,
    val y: Double,
    val z: Double,
    val headingRad: Double,
)

@Serializable
data class Navigation(
    val remainingDistanceM: Float? = null,
    val remainingTimeS: Float? = null,
    val speedLimitMps: Float? = null,
)

/**
 * The places of the player's current job, as the game names them in its data (`lyon`, `tradeaux`). Absent
 * parts are places the game did not name; the whole object is absent when the PC cannot read a job.
 */
@Serializable
data class JobPlaces(
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val destinationCity: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val destinationCompany: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val sourceCity: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val sourceCompany: String? = null,
    /** When the delivery is due, on the game's clock ([TelemetrySnapshot.gameTimeMinutes]). */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val deliveryTimeMinutes: Long? = null,
    /** False while the load is still to be picked up; the game's GPS then leads there, not to the destination. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val cargoLoaded: Boolean? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** The load's name, in the game's language. */
    val cargo: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val cargoMassKg: Int? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** In the game's own currency. */
    val income: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val plannedDistanceKm: Int? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** The places' names in the game's language; the ids above are what a route is looked for by. */
    val destinationCityName: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val destinationCompanyName: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val sourceCityName: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val sourceCompanyName: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** Only for a coach job; the fields above are then about the stage from one of its stops to the next. */
    val coach: CoachJob? = null,
) {
    val hasDestination get() = destinationCity != null || destinationCompany != null
}

/** The line or tour of a coach job: all its [stops] in order, and the index of the one being driven to. */
@Serializable
data class CoachJob(val stops: List<CoachStop>, val next: Int)

/** A stop of a coach job. Times are on the game's clock; what is not known, or has not happened yet, is absent. */
@Serializable
data class CoachStop(
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** What [id] names, in the game's word: `city`, or another for a tourist stop. */
    val kind: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val id: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** In the game's language. */
    val name: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val arrivedMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val departurePlannedMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** How many passengers plan to get on. */
    val boarding: Int? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** How many plan to get off. */
    val leaving: Int? = null,
)

/** How far the truck is along the CabPilot route (not the game's own GPS), measured on route [revision]. */
@Serializable
data class RouteProgress(
    val revision: Long,
    val remainingDistanceM: Float,
    val remainingTimeS: Float,
    /** How far from the route line; large when the truck has left it. */
    val offRouteM: Float,
    val arrived: Boolean,
    /**
     * How much of [remainingDistanceM] is on ferry and train lines, in meters on the map as that is.
     * [crossingDistanceM] is the same lines by the game's own count.
     */
    val ferryDistanceM: Float,
    /**
     * The ferry and train lines still ahead, together, in meters as the game's GPS counts them: 0 when there is none,
     * null when the route data does not say.
     */
    val crossingDistanceM: Float? = null,
    /** How long they take, on the game's clock. */
    val crossingTimeS: Float? = null,
    /** Along the route to the first of its [RouteUpdate.vias]; null when there is none ahead. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val viaDistanceM: Float? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val viaTimeS: Float? = null,
    /** How much of [viaDistanceM] is on ferry and train lines; null with it. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val viaFerryDistanceM: Float? = null,
    /** How much of [ferryDistanceM] is on trains; null when the PC does not know which of the two a line is. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val trainDistanceM: Float? = null,
    /** As [trainDistanceM], of [viaFerryDistanceM]. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val viaTrainDistanceM: Float? = null,
)

/** How worn or damaged each part is, from 0 (whole) to 1. */
@Serializable
data class Damage(
    val engine: Float? = null,
    val transmission: Float? = null,
    val cabin: Float? = null,
    val chassis: Float? = null,
    val wheels: Float? = null,
    /** The worst part of any trailer that is coupled. */
    val trailer: Float? = null,
    /** Of the job's load. */
    val cargo: Float? = null,
)

@Serializable(with = GameEventKindSerializer::class)
enum class GameEventKind(val wire: String) {
    FINED("fined"),
    TOLLGATE_PAID("tollgate_paid"),
    FERRY("ferry"),
    TRAIN("train"),
    JOB_DELIVERED("job_delivered"),
    UNKNOWN("unknown"),
}

object GameEventKindSerializer : FallbackEnumSerializer<GameEventKind>(
    "GameEventKind", GameEventKind.entries, { it.wire }, GameEventKind.UNKNOWN,
)

/** Something that happened in the game; a later one of a session has a greater [sequence]. */
@Serializable
data class GameEvent(
    val sequence: Long,
    val kind: GameEventKind,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** The fine, the toll, the fare or the pay, in the game's own currency. */
    val amount: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** What a fine is for, as the game's id. */
    val offence: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** Where a ferry or train goes from and [to], by name in the game's language. */
    val from: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val to: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val earnedXp: Int? = null,
)

/** Why the truck will not get to the destination of its job as it is going: the time or the fuel does not last to it. */
enum class TripWarning(val wire: String) {
    DEADLINE("deadline"),
    SLEEP("sleep"),
    FUEL("fuel"),
}

@Serializable
data class TelemetrySnapshot(
    val schemaVersion: Int,
    val sessionId: String,
    val sequence: Long,
    /** The server's wall clock. Never compare it with this device's clock. */
    val timestampMs: Long,
    val gameStatus: GameStatus,
    val game: GameKind,
    val vehicle: Vehicle,
    val position: Position? = null,
    val navigation: Navigation,
    /** The game's clock in game minutes. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val gameTimeMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val sourceMapId: String? = null,
    /** The profile that is running, when the PC has identified the active map. Never a reason to hide the gauges. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val profile: ProfileRef? = null,
    /** The places of the player's job, when the PC can read them. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val job: JobPlaces? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** How satisfied the passengers are, from 0 to 1. Only during a coach job. */
    val passengerSatisfaction: Float? = null,
    /** Progress along the current route; see [RouteUpdate]. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val route: RouteProgress? = null,
    /** What to do next along that route; null without one, off it, and from a PC that leaves it to the app. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val guidance: Guidance? = null,
    /** What the PC warns of on the way to the job's destination, by name; see [warnings]. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val tripWarnings: List<String> = emptyList(),
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val damage: Damage? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** The last event of each kind, oldest first. */
    val events: List<GameEvent> = emptyList(),
) {
    /** Those of [tripWarnings] that this app knows. */
    val warnings: Set<TripWarning> get() = TripWarning.entries.filter { it.wire in tripWarnings }.toSet()
}
