package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonPrimitive

// LAN API v1 messages. The Rust types in crates/cabpilot-protocol are the reference; both sides
// read docs/protocol/fixtures/api-messages.json in their tests.

/** Lenient on input (a newer server may add fields), explicit on output (absent means null). */
val ProtocolJson: Json = Json {
    ignoreUnknownKeys = true
    explicitNulls = true
    encodeDefaults = true
}

/** An enum that turns a value this client does not know into [unknown] instead of failing. */
abstract class FallbackEnumSerializer<E : Enum<E>>(
    name: String,
    private val values: List<E>,
    private val wire: (E) -> String,
    private val unknown: E,
) : KSerializer<E> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor(name, PrimitiveKind.STRING)
    override fun serialize(encoder: Encoder, value: E) = encoder.encodeString(wire(value))
    override fun deserialize(decoder: Decoder): E {
        val text = decoder.decodeString()
        return values.firstOrNull { wire(it) == text } ?: unknown
    }
}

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
data class ServerInfo(
    val serverId: String,
    val apiMajor: Int,
    val schemaVersion: Int,
    val displayName: String,
)

@Serializable
class PairRequest(val secret: String, val deviceName: String) {
    // A pairing secret must never reach a log.
    override fun toString() = "PairRequest(secret=<redacted>, deviceName=$deviceName)"
}

@Serializable
data class Credential(val deviceId: String, val token: String) {
    // A token must never reach a log.
    override fun toString() = "Credential(deviceId=$deviceId, token=<redacted>)"
}

@Serializable
data class ApiError(val code: String, val message: String = "")

object ErrorCode {
    const val UNAUTHORIZED = "unauthorized"
    const val PAIRING_REJECTED = "pairing_rejected"
    const val PAIRING_DENIED = "pairing_denied"
    const val PAIRING_UNAVAILABLE = "pairing_unavailable"
    const val TOO_MANY_DEVICES = "too_many_devices"
    const val BAD_REQUEST = "bad_request"
    const val TOO_MANY_CONNECTIONS = "too_many_connections"
    const val TOO_MANY_DOWNLOADS = "too_many_downloads"
    const val NOT_FOUND = "not_found"
    const val TOO_MANY_VIAS = "too_many_vias"
    const val TOO_MANY_REQUESTS = "too_many_requests"
    const val INTERNAL = "internal_error"
}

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
    val electricsOn: Boolean? = null,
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
    val steering: Float? = null,
    val throttle: Float? = null,
    val brake: Float? = null,
    val clutch: Float? = null,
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
    val pitchRad: Double,
    val rollRad: Double,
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
    val arrivalPlannedMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val arrivedMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val departurePlannedMinutes: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val departedMinutes: Long? = null,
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

@Serializable(with = DestinationSourceSerializer::class)
enum class DestinationSource(val wire: String) {
    /** The destination of the player's job. */
    JOB("job"),

    /** A point chosen on a device. */
    USER("user"),
    UNKNOWN("unknown"),
}

object DestinationSourceSerializer : FallbackEnumSerializer<DestinationSource>(
    "DestinationSource", DestinationSource.entries, { it.wire }, DestinationSource.UNKNOWN,
)

/** A place a route leads to, in world meters (x east, z south). */
@Serializable
data class Destination(
    val x: Double,
    val z: Double,
    val source: DestinationSource,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val label: String? = null,
)

@Serializable(with = RouteStatusSerializer::class)
enum class RouteStatus(val wire: String) {
    /** No destination: nothing to draw. */
    IDLE("idle"),

    /** A route is there; its line is in [RouteUpdate.line]. */
    READY("ready"),

    /** A destination is set and the map has no way to it from here. */
    NO_ROUTE("no_route"),

    /** The map the game runs has no route data on the PC; build the map again. */
    NO_ROUTE_DATA("no_route_data"),
    UNKNOWN("unknown"),
}

object RouteStatusSerializer : FallbackEnumSerializer<RouteStatus>(
    "RouteStatus", RouteStatus.entries, { it.wire }, RouteStatus.UNKNOWN,
)

/** What a stretch of the route is, when it is not plain road. */
/** What a route should be, as the "Navigation mode" of the game's own options. The PC keeps it: one for all devices. */
@Serializable(with = NavigationModeSerializer::class)
enum class NavigationMode(val wire: String) {
    /** Quick without being much longer for it, and with few traffic lights. */
    BEST("best"),

    /** The fewest meters. */
    SHORTEST("shortest"),

    /** Off the highways, wherever there is another way. */
    SMALL_ROADS("small_roads"),
    UNKNOWN("unknown"),
    ;

    companion object {
        /** The ones a driver can choose. */
        val choices = entries - UNKNOWN
    }
}

object NavigationModeSerializer : FallbackEnumSerializer<NavigationMode>(
    "NavigationMode", NavigationMode.entries, { it.wire }, NavigationMode.UNKNOWN,
)

/** The body of `PUT /api/v1/navigation/mode`. */
@Serializable
data class SetNavigationMode(val mode: NavigationMode)

@Serializable(with = StretchKindSerializer::class)
enum class StretchKind(val wire: String) {
    JUNCTION("junction"),
    ROUNDABOUT("roundabout"),
    LINE("line"),
    U_TURN("u_turn"),
    UNKNOWN("unknown"),
}

object StretchKindSerializer : FallbackEnumSerializer<StretchKind>(
    "StretchKind", StretchKind.entries, { it.wire }, StretchKind.UNKNOWN,
)

/** The way to take where the road parts or crosses another. */
@Serializable(with = ForkSideSerializer::class)
enum class ForkSide(val wire: String) {
    LEFT("left"),
    RIGHT("right"),

    /** Straight on over a crossing. */
    STRAIGHT("straight"),
    UNKNOWN("unknown"),
}

object ForkSideSerializer : FallbackEnumSerializer<ForkSide>(
    "ForkSide", ForkSide.entries, { it.wire }, ForkSide.UNKNOWN,
)

/** A split of the road on the route or a crossing it goes straight over, by the index of its point of [RouteUpdate.line]. */
@Serializable
data class RouteFork(val point: Int, val side: ForkSide)

/** A direction a lane leads in. */
@Serializable(with = LaneWaySerializer::class)
enum class LaneWay(val wire: String) {
    SHARP_LEFT("sharp_left"),
    LEFT("left"),
    SLIGHT_LEFT("slight_left"),
    THROUGH("through"),
    SLIGHT_RIGHT("slight_right"),
    RIGHT("right"),
    SHARP_RIGHT("sharp_right"),
    UTURN("u_turn"),
    UNKNOWN("unknown"),
}

object LaneWaySerializer : FallbackEnumSerializer<LaneWay>(
    "LaneWay", LaneWay.entries, { it.wire }, LaneWay.UNKNOWN,
)

/** One lane into a junction: where it leads, from left to right (nothing when nowhere), and whether the route goes on from it. */
@Serializable
data class RouteLane(
    val ways: List<LaneWay> = emptyList(),
    @SerialName("use")
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val used: Boolean = false,
)

/** The lanes into a junction, from left to right, by the index of the point of [RouteUpdate.line] where it begins. */
@Serializable
data class RouteLanes(val point: Int, val lanes: List<RouteLane> = emptyList())

/**
 * A stretch of [RouteUpdate.line] that is not plain road, by the indices of its first and last point (so it still
 * fits after the line was thinned). [exit] is, for a roundabout, the exit taken (1 is the first after the entry);
 * 0 when not known. [train] is, for a line, whether it is a train and not a ferry; null when not known.
 */
@Serializable
data class RouteStretch(
    val kind: StretchKind,
    val firstPoint: Int,
    val lastPoint: Int,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val exit: Int = 0,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val train: Boolean? = null,
)

/**
 * The CabPilot route as the PC works it out. It is sent when it changes, not with every snapshot; progress
 * along it rides in the snapshots. [line] is `x0, z0, x1, z1, ...` in world meters.
 */
@Serializable
data class RouteUpdate(
    val revision: Long,
    val status: RouteStatus,
    /** What routes should be, also while there is none; null from a PC that knows no modes. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val mode: NavigationMode? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val destination: Destination? = null,
    val line: List<Float> = emptyList(),
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val lengthM: Float? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val timeS: Float? = null,
    /**
     * Where the line passes through junctions, roundabouts, lines and turns round; none when it is plain road all the
     * way.
     */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val stretches: List<RouteStretch> = emptyList(),
    /** Where the route takes one side of a split or goes straight on over a crossing. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val forks: List<RouteFork> = emptyList(),
    /**
     * Where the route comes to a traffic light, by the indices of the points of [line], in order. The game does not say
     * what a light shows or for how long.
     */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val lights: List<Int> = emptyList(),
    /** The lanes to use where the route comes to a junction that not every lane leads on from, in order. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val lanes: List<RouteLanes> = emptyList(),
    /** The stops still to make before the destination, in order. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val vias: List<RouteVia> = emptyList(),
    /** How much of [lengthM] is on ferry and train lines; null with it. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val ferryLengthM: Float? = null,
    /** How much of [ferryLengthM] is on trains; null when the PC does not know which of the two a line is. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val trainLengthM: Float? = null,
) {
    val isReady get() = status == RouteStatus.READY && line.size >= 4 && line.size % 2 == 0
}

/** How many stops the PC keeps before a destination. */
const val MAX_VIAS = 3

/** A stop on the way to the destination (world meters: x east, z south). */
@Serializable
data class RouteVia(
    /** What to remove it by. */
    val id: Long,
    val x: Double,
    val z: Double,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val label: String? = null,
    /** What the driver does there, as the PC names it: a kind from a newer PC is no reason to lose the route. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val kind: String? = null,
    /** The index of the point of [RouteUpdate.line] where the route reaches it; null while there is no line. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val point: Int? = null,
) {
    /** [kind], when this app knows it. */
    val stopKind: StopKind? get() = StopKind.entries.firstOrNull { it.name.lowercase() == kind }
}

/** The body of `POST /api/v1/navigation/via`: a stop to make before the destination, after those already there. */
@Serializable
data class AddVia(
    val x: Double,
    val z: Double,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val label: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val kind: StopKind? = null,
)

/** The body of `PUT /api/v1/navigation/destination`. */
@Serializable
data class SetDestination(
    val x: Double,
    val z: Double,
    /** What to call the place, for one picked from a search. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val label: String? = null,
)

/** The body of `POST /api/v1/navigation/search`. */
@Serializable
data class PlaceSearch(val query: String)

/**
 * How far a place is from the truck by the route CabPilot would take there, in meters on the map: what is driven
 * ([roadM]) and, apart from it, what is on ferry and train lines ([ferryM], 0 when there is none). [trainM] is how much
 * of that is on trains, null when the PC does not know which of the two a line is. [timeS] is the time of the whole.
 */
@Serializable
data class Way(val roadM: Float, val ferryM: Float, val timeS: Float, val trainM: Float? = null)

/** A city, or a company's depot, that a search found (world meters: x east, z south). */
@Serializable
data class FoundPlace(
    /** The company's name, or the city's for a city. */
    val name: String,
    /** The city a company's depot is in; null for a city itself. */
    val city: String? = null,
    val x: Double,
    val z: Double,
    /** Null when the truck's place is unknown or no road leads there. */
    val way: Way? = null,
)

/** The answer to a [PlaceSearch], best first. */
@Serializable
data class PlaceList(val places: List<FoundPlace>)

/** What a driver can ask to be led to: a gas station, a place to park and sleep, a repair service, or a garage (whether or not it is the player's: the map does not say). */
@Serializable
enum class StopKind {
    @SerialName("fuel") FUEL,
    @SerialName("rest") REST,
    @SerialName("repair") REPAIR,
    @SerialName("garage") GARAGE,
}

/** The body of `POST /api/v1/navigation/stops`. */
@Serializable
data class NearbyStops(val kind: StopKind)

/** A stop of one kind (world meters: x east, z south), as the PC's route reaches it. */
@Serializable
data class FoundStop(
    val x: Double,
    val z: Double,
    /** Seconds CabPilot's route takes to get there. */
    val timeS: Float,
    val way: Way,
)

/** The answer to [NearbyStops], the quickest to reach first. */
@Serializable
data class StopList(val stops: List<FoundStop>)

/**
 * The body of `POST /api/v1/navigation/locate` and `POST /api/v1/navigation/distance`: a point of the map (world meters:
 * x east, z south).
 */
@Serializable
data class WhereIs(val x: Double, val z: Double)

/** The city nearest to the point asked about, and the country it is in. */
@Serializable
data class Whereabouts(
    val city: String,
    /** Absent when the map does not say which country the city is in. */
    val country: String? = null,
    /** Straight-line meters from the point to the city's nearest center. */
    val distanceM: Float,
)

/**
 * A game profile: [id] is its folder name (the name as upper-case hex) and [name] what the player called it.
 * A map is built for one profile, so the profile in the game says which downloaded map to open.
 */
@Serializable
data class ProfileRef(val id: String, val name: String)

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
    /** The fine, the toll or the pay, in the game's own currency. */
    val amount: Long? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** What a fine is for, as the game's id. */
    val offence: String? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val earnedXp: Int? = null,
)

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
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val damage: Damage? = null,
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    /** The last event of each kind, oldest first. */
    val events: List<GameEvent> = emptyList(),
)

/** One message of the WebSocket stream. */
sealed interface StreamEvent {
    data class Hello(val schemaVersion: Int, val serverId: String, val deviceId: String) : StreamEvent
    data class Snapshot(val snapshot: TelemetrySnapshot) : StreamEvent
    data class Status(val report: GameStatusReport) : StreamEvent
    data class Route(val route: RouteUpdate) : StreamEvent
    /** Whether the PC can press buttons in the game: after [Hello], and whenever it changes. */
    data class Controls(val state: ControlsState) : StreamEvent
    data class Bye(val reason: String) : StreamEvent

    /** A message type from a newer server. Skipped, never fatal. */
    data class Unknown(val type: String) : StreamEvent
}

/** Thrown for a stream message that claims a known type but is malformed. */
class ProtocolException(message: String, cause: Throwable? = null) : Exception(message, cause)

fun decodeStreamEvent(text: String): StreamEvent {
    val element: JsonElement = try {
        ProtocolJson.parseToJsonElement(text)
    } catch (error: Exception) {
        throw ProtocolException("stream message is not JSON", error)
    }
    val obj: JsonObject = (element as? JsonObject) ?: throw ProtocolException("stream message is not an object")
    val type = obj["type"]?.jsonPrimitive?.content ?: throw ProtocolException("stream message has no type")
    return try {
        when (type) {
            "hello" -> StreamEvent.Hello(
                schemaVersion = obj.getValue("schemaVersion").jsonPrimitive.content.toInt(),
                serverId = obj.getValue("serverId").jsonPrimitive.content,
                deviceId = obj.getValue("deviceId").jsonPrimitive.content,
            )
            "telemetry.snapshot" -> StreamEvent.Snapshot(ProtocolJson.decodeFromJsonElement(TelemetrySnapshot.serializer(), obj))
            "game.status" -> StreamEvent.Status(ProtocolJson.decodeFromJsonElement(GameStatusReport.serializer(), obj))
            "navigation.route" -> StreamEvent.Route(ProtocolJson.decodeFromJsonElement(RouteUpdate.serializer(), obj))
            "controls.status" -> StreamEvent.Controls(ControlsState.fromWire(obj.getValue("state").jsonPrimitive.content))
            "bye" -> StreamEvent.Bye(obj.getValue("reason").jsonPrimitive.content)
            else -> StreamEvent.Unknown(type)
        }
    } catch (error: ProtocolException) {
        throw error
    } catch (error: Exception) {
        throw ProtocolException("malformed '$type' message", error)
    }
}

