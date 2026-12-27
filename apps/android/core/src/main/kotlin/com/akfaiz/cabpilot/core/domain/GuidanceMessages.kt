package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.Serializable

/** What to do at a maneuver, as the PC names it. */
@Serializable(with = TurnSerializer::class)
enum class Turn(val wire: String) {
    LEFT("left"),
    RIGHT("right"),
    SLIGHT_LEFT("slight_left"),
    SLIGHT_RIGHT("slight_right"),
    SHARP_LEFT("sharp_left"),
    SHARP_RIGHT("sharp_right"),
    UTURN("u_turn"),
    ROUNDABOUT("roundabout"),

    /** Board a ferry: the route leaves the road. */
    FERRY("ferry"),

    /** Board a train. */
    TRAIN("train"),

    /** Board one of the two, where the PC does not know which. */
    CROSSING("crossing"),

    /** Take the left side where the road parts. */
    KEEP_LEFT("keep_left"),
    KEEP_RIGHT("keep_right"),

    /** Leave a motorway or another large road by an exit on the left. */
    EXIT_LEFT("exit_left"),
    EXIT_RIGHT("exit_right"),

    /** Go straight on over a crossing. */
    STRAIGHT("straight"),

    /** The destination, or the next stop on the way. */
    ARRIVE("arrive"),

    /** One that a newer PC names and this app does not know. It is never taken for the arrival. */
    UNKNOWN("unknown"),
    ;

    /** Whether something else carries the truck from here. */
    val boards: Boolean get() = this == FERRY || this == TRAIN || this == CROSSING
}

object TurnSerializer : FallbackEnumSerializer<Turn>("Turn", Turn.entries, { it.wire }, Turn.UNKNOWN)

/** The maneuver that follows another one closely. For a roundabout, [exit] is the exit to take, 0 when not known. */
@Serializable
data class Then(
    val turn: Turn,
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val exit: Int = 0,
)

/** Which lanes to use, as far as it can be said in a few words. */
@Serializable
data class LaneChoice(val side: Side, val count: Int) {
    /** The part of the road the lanes are on. */
    @Serializable(with = LaneSideSerializer::class)
    enum class Side(val wire: String) {
        LEFT("left"),
        MIDDLE("middle"),
        RIGHT("right"),
        UNKNOWN("unknown"),
    }
}

object LaneSideSerializer : FallbackEnumSerializer<LaneChoice.Side>(
    "LaneSide", LaneChoice.Side.entries, { it.wire }, LaneChoice.Side.UNKNOWN,
)

/**
 * One announcement, as what it says and not as words: the words belong to the app, which has them in the language of
 * the device (and the voice that reads them).
 */
@Serializable
data class Cue(
    /** A later announcement has a greater number. The PC starts over when it restarts; see [CueTracker]. */
    val sequence: Long,
    val turn: Turn,
    /** For a roundabout, the exit to take (1 is the first), 0 when not known. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val exit: Int = 0,
    /** "In this many meters"; null when the announcement says the maneuver plainly, without a distance. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val inMeters: Int? = null,
    /** The lanes to use, named in one announcement of each maneuver. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val lanes: LaneChoice? = null,
    /** What to do right after it. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val then: Then? = null,
    /** On a roundabout, right before its exit: leave it now. Worth nothing late, so it waits for no other announcement. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val leaveNow: Boolean = false,
)

/** What to do next along the route, as the PC works it out for every device: the app only shows and says it. */
@Serializable
data class Guidance(
    /** The [RouteUpdate.revision] this is measured on. */
    val revision: Long,
    val turn: Turn,
    /** For a roundabout, the exit to take (1 is the first), 0 when not known. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val exit: Int = 0,
    /** Meters along the route to it, on a roundabout to its exit; 0 from a ferry's or train's terminal until the truck is over. */
    val distanceM: Float,
    /** Meters along the route to the next traffic light; null while none is near. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val lightDistanceM: Float? = null,
    /** The lanes to choose from there, from left to right, once it is near; none when any will do or it is not known. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val lanes: List<RouteLane> = emptyList(),
    /** Those of [lanes] to use in a few words; null when they do not lie together. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val laneChoice: LaneChoice? = null,
    /** Which of their arrows shows the way through a roundabout; null for anything else, where [turn] says it. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val arrow: LaneWay? = null,
    /** What to do right after it, once it is near; null when there is time to say that later. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val then: Then? = null,
    /** The announcements that still hold, oldest first. */
    @EncodeDefault(EncodeDefault.Mode.NEVER)
    val cues: List<Cue> = emptyList(),
)
