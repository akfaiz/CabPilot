package com.akfaiz.cabpilot.core.presentation

import kotlin.math.hypot
import kotlin.math.roundToInt
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GamePoint
import com.akfaiz.cabpilot.core.domain.LonLat
import com.akfaiz.cabpilot.core.domain.RouteProgress
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.StretchKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Trip
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.Way

/**
 * A length for people, in the units it was asked for. Not [long]: a whole [value] in metres or feet. [long]:
 * kilometres or miles, with one decimal below 100, written as the default locale does: the app sets that to its language.
 */
data class DistanceText(val value: String, val long: Boolean)

/** A time for people: [hours] may be 0; [minutes] is 0..59. */
data class DurationText(val hours: Int, val minutes: Int)

fun Display.distance(meters: Float, units: UnitSystem = UnitSystem.METRIC): DistanceText {
    val imperial = units == UnitSystem.IMPERIAL
    // Below 1,000 m, or 1,000 ft, the short unit says more.
    val shortBelow = if (imperial) 304.8f else 1000f
    val longUnit = if (imperial) 1609.344f else 1000f
    return when {
        !meters.isFinite() || meters < 0f -> DistanceText("–", false)
        meters < shortBelow -> {
            val short = if (imperial) meters * 3.28084f else meters
            DistanceText(((short / 10f).roundToInt() * 10).toString(), false)
        }
        meters < 100f * longUnit -> DistanceText("%.1f".format(meters / longUnit), true)
        else -> DistanceText((meters / longUnit).roundToInt().toString(), true)
    }
}

/** Rounded up to the minute, so a route is never shown as shorter than it is. */
fun Display.duration(seconds: Float): DurationText {
    val total = if (seconds.isFinite() && seconds > 0f) kotlin.math.ceil(seconds / 60f).toInt() else 0
    return DurationText(total / 60, total % 60)
}

/** What the game's own GPS says is left: meters of its road, and seconds on the game's clock. */
data class GameFigures(
    val distanceM: Float,
    val timeS: Float,
    /** The part of both that is to be driven, without the ferries and trains; null while that is not known. */
    val road: RoadFigures? = RoadFigures(distanceM, timeS),
)

/** The driving left: what uses up the fuel and the driver, who rests aboard a ferry or a train. */
data class RoadFigures(val distanceM: Float, val timeS: Float)

/**
 * A length by its parts, so that the driving is never told as one figure with the ferries and trains. [crossingM] is
 * what is on lines of which the PC does not know which of the two they are; [ferryM] and [trainM] are 0 then.
 */
data class WayLength(val roadM: Float, val ferryM: Float = 0f, val trainM: Float = 0f, val crossingM: Float = 0f) {
    /** Whether any of it is not driven. */
    val crosses: Boolean get() = ferryM > 0f || trainM > 0f || crossingM > 0f

    companion object {
        /**
         * [totalM] of which [linesM] is on ferry and train lines, and [trainM] of that on trains. All of it is road
         * where the PC does not say how much is on lines.
         */
        fun of(totalM: Float, linesM: Float?, trainM: Float?): WayLength {
            val lines = (linesM ?: 0f).coerceIn(0f, maxOf(0f, totalM))
            val road = totalM - lines
            return when {
                trainM == null -> WayLength(road, crossingM = lines)
                // What is left of adding up fractions is no ferry of its own.
                trainM < LEAST_PART_M -> WayLength(road, ferryM = lines)
                lines - trainM < LEAST_PART_M -> WayLength(road, trainM = lines)
                else -> WayLength(road, ferryM = lines - trainM, trainM = trainM)
            }
        }

        internal const val LEAST_PART_M = 1f
    }
}

/** The parts of the way to a place. */
val Way.length: WayLength get() = WayLength.of(roadM + ferryM, ferryM, trainM)

/** A stop to make on the way; [at] is null when it is not on this map. */
data class StopOnRoute(val id: Long, val label: String?, val kind: StopKind?, val at: LonLat?)

/**
 * What the map draws of a route, in synthetic longitude and latitude. It stays the same while the truck drives along the
 * route, so a screen makes it once for each [RouteUpdate] and not with every snapshot: the line has thousands of points.
 */
class RouteLine(
    /** `lon, lat` pairs, in order. */
    val points: List<LonLat>,
    val destination: LonLat?,
    /** The stops still to make before the destination, in order. */
    val stops: List<StopOnRoute>,
    /** Where it is on ferries and trains, in shares of its length from its start. */
    val crossings: List<ClosedFloatingPointRange<Float>> = emptyList(),
)

/**
 * A trip as a line from its start (0) to its end (1): how much of it is [done], and where it is on ferries and trains.
 * By meters on the map, like the line drawn there, and not by the game's own count.
 */
data class TripShare(val done: Float, val crossings: List<ClosedFloatingPointRange<Float>>) {
    /** Rounded down, so that it is not all done before the truck is there. */
    val percent: Int get() = (done * 100f).toInt()
}

/** The route on the map: what is [drawn] of it, and what the card says. */
class RouteOnMap(
    val drawn: RouteLine,
    val label: String?,
    val source: DestinationSource?,
    /** Null while the progress in the snapshots is not for this route (a route that just changed) or not live. */
    val progress: RouteProgress?,
    val lengthM: Float?,
    val timeS: Float?,
    /**
     * The game's figures to the destination of the job, which are the ones on the truck's own dashboard: much larger
     * than the distance on the map, and on the game's clock. Null for a point chosen on a device (the game does not
     * lead there), while the load is still to be picked up (it leads to the load), or while the game does not say.
     */
    val game: GameFigures? = null,
    /** How much of [lengthM] is on ferry and train lines; null when the PC does not say. */
    val ferryLengthM: Float? = null,
    /** How much of [ferryLengthM] is on trains; null when the PC does not know. */
    val trainLengthM: Float? = null,
    /** Null when the PC does not tell of it. */
    val trip: Trip? = null,
) {
    /** How far the trip has come; null when the PC does not tell of it. */
    val tripShare: TripShare?
        get() {
            val length = lengthM ?: return null
            val before = trip?.doneM ?: return null
            val whole = before + length
            if (!whole.isFinite() || whole <= 0f) return null
            fun share(meters: Float) = (meters / whole).coerceIn(0f, 1f)
            val left = progress?.remainingDistanceM ?: length
            return TripShare(share(whole - left), drawn.crossings.map { share(before + it.start * length)..share(before + it.endInclusive * length) })
        }

    /** The stops still to make before the destination, in order. */
    val stops: List<StopOnRoute> get() = drawn.stops

    /** The stop the truck is on its way to; null when it goes straight to the destination. */
    val nextStop: StopOnRoute? get() = stops.firstOrNull()

    /** Whether a stop for this is on the way. */
    fun stopsFor(kind: StopKind): Boolean = stops.any { it.kind == kind }

    /** Whether a stop on the way sees to what [warning] is about: sleep or fuel before the destination. */
    fun settles(warning: TripWarning): Boolean = when (warning) {
        TripWarning.SLEEP -> stopsFor(StopKind.REST)
        TripWarning.FUEL -> stopsFor(StopKind.FUEL)
        TripWarning.DEADLINE -> false
    }

    /** The truck has left the line. */
    val offRoute: Boolean get() = progress != null && progress.offRouteM > OFF_ROUTE_M

    /**
     * The truck is there. For a job the PC leads to the gate of the company's yard, which can be a yard's length
     * from where the load is left, so being within [JOB_ARRIVED_M] of it counts too.
     */
    val arrived: Boolean
        get() = progress != null && nextStop == null &&
            (progress.arrived || (source == DestinationSource.JOB && !offRoute && progress.remainingDistanceM <= JOB_ARRIVED_M))

    /**
     * The game's figures while the panel is to show them. Near the end it counts as the turn card does, in meters
     * on the map, so that one distance to the destination is on the screen, not two.
     */
    val panelGame: GameFigures? get() = game?.takeIf { progress == null || progress.remainingDistanceM >= NEAR_ARRIVAL_M }

    /**
     * How far it still is to the destination, as the panel counts it: by the game's figures where it shows those, else
     * in meters on the map, all of the way until the progress is known. The game's figures are in one piece while the
     * part that is to be driven is not known.
     */
    val wayLeft: WayLength?
        get() {
            val game = panelGame
            return when {
                game != null -> {
                    val lines = game.road?.let { game.distanceM - it.distanceM }
                    WayLength.of(game.distanceM, lines, lines?.let(::gameTrainM))
                }
                progress != null -> WayLength.of(progress.remainingDistanceM, progress.ferryDistanceM, progress.trainDistanceM)
                else -> lengthM?.let { WayLength.of(it, ferryLengthM, trainLengthM) }
            }
        }

    /**
     * How much of the [linesM] that the game counts is on trains: all or nothing by what is still ahead on the map,
     * whose meters are not the game's. Null when both a ferry and a train are ahead, or it is not known.
     */
    private fun gameTrainM(linesM: Float): Float? {
        val lines = progress?.ferryDistanceM ?: return null
        val train = progress.trainDistanceM ?: return null
        return if (train < WayLength.LEAST_PART_M) 0f else linesM.takeIf { lines - train < WayLength.LEAST_PART_M }
    }

    /** How far it is to [nextStop], in meters on the map; null when there is none or it is not known. */
    val wayToNextStop: WayLength? get() = progress?.viaDistanceM?.let { WayLength.of(it, progress.viaFerryDistanceM, progress.viaTrainDistanceM) }

    private companion object {
        const val OFF_ROUTE_M = 40f
        const val JOB_ARRIVED_M = 60f
        const val NEAR_ARRIVAL_M = 300f
    }
}

/** The line of a route that is ready, of the points inside the package; null when those make no line. */
fun VectorManifest.lineOnMap(route: RouteUpdate?): RouteLine? {
    if (route == null || !route.isReady) return null
    val points = ArrayList<LonLat>(route.line.size / 2)
    for (i in 0 until route.line.size - 1 step 2) {
        val x = route.line[i].toDouble()
        val z = route.line[i + 1].toDouble()
        projection.toLonLat(x, z)?.let(points::add)
    }
    if (points.size < 2) return null
    val stops = route.vias.map { StopOnRoute(it.id, it.label, it.stopKind, projection.toLonLat(it.x, it.z)) }
    return RouteLine(points, route.destination?.let { projection.toLonLat(it.x, it.z) }, stops, crossingsOf(route))
}

/** Where the line of [route] is on ferries and trains, in shares of its length. */
private fun crossingsOf(route: RouteUpdate): List<ClosedFloatingPointRange<Float>> {
    val lines = route.stretches.filter { it.kind == StretchKind.LINE }
    if (lines.isEmpty()) return emptyList()
    val along = FloatArray(route.line.size / 2)
    for (i in 1 until along.size) {
        along[i] = along[i - 1] + hypot(route.line[2 * i] - route.line[2 * i - 2], route.line[2 * i + 1] - route.line[2 * i - 1])
    }
    val whole = along.last()
    if (!whole.isFinite() || whole <= 0f) return emptyList()
    return lines.mapNotNull {
        val from = along.getOrNull(it.firstPoint) ?: return@mapNotNull null
        val to = along.getOrNull(it.lastPoint) ?: return@mapNotNull null
        (from / whole..to / whole).takeIf { to > from }
    }
}

/**
 * What of the PC's route may be drawn on this map: only a route that is ready, only while the game runs the
 * mods and files this package was built from (the same identity rule as the truck), and only the points
 * inside the package. Progress counts only when it is measured on this very route and is fresh. [drawn] is the
 * [lineOnMap] of this [route], for a caller that keeps it from one snapshot to the next.
 */
fun VectorManifest.routeOnMap(
    snapshot: TelemetrySnapshot?,
    route: RouteUpdate?,
    fresh: Boolean,
    drawn: RouteLine? = lineOnMap(route),
): RouteOnMap? {
    if (route == null || drawn == null || !matchesMap(snapshot)) return null
    val progress = snapshot?.route?.takeIf { fresh && it.revision == route.revision }
    val toJob = fresh && route.destination?.source == DestinationSource.JOB
    val game = snapshot?.navigation?.takeIf { toJob }?.let {
        val distance = it.remainingDistanceM
        val time = it.remainingTimeS
        if (distance != null && time != null && distance > 0f && time > 0f) GameFigures(distance, time, roadOf(distance, time, route, progress)) else null
    }
    return RouteOnMap(drawn, route.destination?.label, route.destination?.source, progress, route.lengthM, route.timeS, game, route.ferryLengthM, route.trainLengthM, route.trip)
}

/**
 * The game's figures less the ferries and trains on the PC's route. Not known when the PC does not say what those take
 * and its route has one, or when they are more than all that is left: the game then goes another way.
 */
private fun roadOf(distanceM: Float, timeS: Float, route: RouteUpdate, progress: RouteProgress?): RoadFigures? {
    val crossingM = progress?.crossingDistanceM
    val crossingS = progress?.crossingTimeS
    if (crossingM == null || crossingS == null) {
        return RoadFigures(distanceM, timeS).takeUnless { route.stretches.any { it.kind == StretchKind.LINE } }
    }
    return RoadFigures(distanceM - crossingM, timeS - crossingS).takeIf { it.distanceM >= 0f && it.timeS >= 0f }
}

/** A long press at [lon], [lat] asks for a route there: only on a map the game runs, inside the package. */
fun VectorManifest.destinationAt(snapshot: TelemetrySnapshot?, lon: Double, lat: Double): GamePoint? =
    if (matchesMap(snapshot)) projection.fromLonLat(lon, lat) else null
