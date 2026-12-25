package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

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
