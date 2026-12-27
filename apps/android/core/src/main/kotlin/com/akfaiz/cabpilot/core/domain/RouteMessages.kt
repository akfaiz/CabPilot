package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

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

/** What a stretch of the route is, when it is not plain road. */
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

/**
 * A stretch of [RouteUpdate.line] that is not plain road, by the indices of its first and last point (so it still
 * fits after the line was thinned).
 */
@Serializable
data class RouteStretch(val kind: StretchKind, val firstPoint: Int, val lastPoint: Int)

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
    /** The stops still to make before the destination, in order. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val vias: List<RouteVia> = emptyList(),
    /** How much of [lengthM] is on ferry and train lines; null with it. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val ferryLengthM: Float? = null,
    /** How much of [ferryLengthM] is on trains; null when the PC does not know which of the two a line is. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val trainLengthM: Float? = null,
    /** The trip this route is a part of; null while there is no line, and from a PC that does not tell of it. */
    @kotlinx.serialization.EncodeDefault(kotlinx.serialization.EncodeDefault.Mode.NEVER)
    val trip: Trip? = null,
) {
    val isReady get() = status == RouteStatus.READY && line.size >= 4 && line.size % 2 == 0
}

/** The way to a destination from where it began, over all the routes there. */
@Serializable
data class Trip(
    /** What had been driven of it when this route began, in game meters as [RouteUpdate.lengthM]. */
    val doneM: Float,
)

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
