package com.akfaiz.cabpilot.core

import kotlin.test.assertTrue
import kotlin.test.assertFalse
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertSame
import com.akfaiz.cabpilot.core.domain.Destination
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.NearbyStops
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.RouteProgress
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.RouteStretch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.RouteVia
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.SetDestination
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.StretchKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Trip
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.decodeStreamEvent
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.DistanceText
import com.akfaiz.cabpilot.core.presentation.DurationText
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.core.presentation.RoadFigures
import com.akfaiz.cabpilot.core.presentation.TripShare
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.presentation.WayLength
import com.akfaiz.cabpilot.core.presentation.destinationAt
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.duration
import com.akfaiz.cabpilot.core.presentation.length
import com.akfaiz.cabpilot.core.presentation.lineOnMap
import com.akfaiz.cabpilot.core.presentation.routeOnMap
import java.util.Locale

class RouteOnMapTest {
    private val manifest = manifestFor(ByteArray(8) { it.toByte() })

    private fun snapshot(source: String? = manifest.sourceMapId, progress: RouteProgress? = null) = TelemetrySnapshot(
        schemaVersion = 1, sessionId = "s", sequence = 1, timestampMs = 1, gameStatus = GameStatus.DRIVING,
        game = GameKind.ETS2, vehicle = Vehicle(), navigation = Navigation(), sourceMapId = source, route = progress,
    )

    private fun route(
        status: RouteStatus = RouteStatus.READY,
        line: List<Float> = listOf(0f, 0f, 100f, 0f, 200f, 50f),
    ) = RouteUpdate(
        revision = 7, status = status, line = line, lengthM = 2500f, timeS = 150f,
        destination = Destination(200.0, 50.0, DestinationSource.JOB, "Tradeaux, Lyon"),
    )

    private val progress = RouteProgress(7, 1200f, 90f, 2f, false, ferryDistanceM = 0f)

    @Test
    fun a_ready_route_on_the_right_map_is_drawn_with_its_destination() {
        val shown = assertNotNull(manifest.routeOnMap(snapshot(progress = progress), route(), fresh = true))
        assertEquals(3, shown.drawn.points.size)
        assertEquals(manifest.projection.toLonLat(200.0, 50.0), shown.drawn.destination)
        assertEquals("Tradeaux, Lyon", shown.label)
        assertEquals(DestinationSource.JOB, shown.source)
        assertEquals(progress, shown.progress)
    }

    @Test
    fun the_line_stays_the_same_while_the_truck_drives_along_it() {
        val line = assertNotNull(manifest.lineOnMap(route()))
        val first = assertNotNull(manifest.routeOnMap(snapshot(progress = progress), route(), fresh = true, line))
        val next = assertNotNull(manifest.routeOnMap(snapshot(progress = progress.copy(remainingDistanceM = 900f)), route(), fresh = true, line))
        // The map draws another instance anew.
        assertSame(first.drawn, next.drawn)
        assertEquals(900f, next.progress?.remainingDistanceM)
        assertNull(manifest.routeOnMap(snapshot(source = "changed-mods"), route(), fresh = true, line), "kept, but not for this map")
    }

    @Test
    fun the_game_figures_stand_only_beside_the_job_destination_and_while_live() {
        val told = snapshot().copy(navigation = Navigation(remainingDistanceM = 1_054_000f, remainingTimeS = 78_441f))
        assertEquals(GameFigures(1_054_000f, 78_441f), manifest.routeOnMap(told, route(), fresh = true)?.game)
        assertNull(manifest.routeOnMap(told, route(), fresh = false)?.game)
        assertNull(manifest.routeOnMap(snapshot(), route(), fresh = true)?.game, "the game says nothing")
        val half = snapshot().copy(navigation = Navigation(remainingDistanceM = 1_054_000f, remainingTimeS = 0f))
        assertNull(manifest.routeOnMap(half, route(), fresh = true)?.game)
        assertNotNull(manifest.routeOnMap(told.copy(job = JobPlaces(cargoLoaded = false)), route(), fresh = true)?.game, "the way to the load")
        val chosen = route().copy(destination = Destination(200.0, 50.0, DestinationSource.USER))
        assertNull(manifest.routeOnMap(told, chosen, fresh = true)?.game, "the game does not lead to a chosen point")
    }

    @Test
    fun the_way_by_road_is_the_game_figures_less_the_ferries_ahead() {
        val ferry = route().copy(stretches = listOf(RouteStretch(StretchKind.LINE, 0, 1)))
        fun road(route: RouteUpdate, meters: Float?, seconds: Float?): RoadFigures? {
            val told = snapshot(progress = progress.copy(crossingDistanceM = meters, crossingTimeS = seconds))
                .copy(navigation = Navigation(remainingDistanceM = 1_054_000f, remainingTimeS = 209_400f))
            return assertNotNull(manifest.routeOnMap(told, route, fresh = true)?.game).road
        }
        val all = RoadFigures(1_054_000f, 209_400f)
        assertEquals(RoadFigures(4_000f, 600f), road(ferry, 1_050_000f, 208_800f))
        assertEquals(all, road(ferry, 0f, 0f), "the ferry is behind")
        assertEquals(all, road(route(), null, null), "no ferry on the way")
        assertNull(road(ferry, null, null), "a ferry nobody knows the length of")
        assertNull(road(ferry, 1_060_000f, 208_800f), "the game goes another way")
    }

    @Test
    fun the_ferry_is_told_apart_from_the_road_in_whichever_figures_are_shown() {
        val ferry = route().copy(stretches = listOf(RouteStretch(StretchKind.LINE, 0, 1)), ferryLengthM = 900f, trainLengthM = 0f)
        val sailing = progress.copy(
            crossingDistanceM = 1_050_000f, crossingTimeS = 208_800f, ferryDistanceM = 900f, viaDistanceM = 1000f, viaFerryDistanceM = 900f,
            trainDistanceM = 0f, viaTrainDistanceM = 0f,
        )
        fun shown(route: RouteUpdate, progress: RouteProgress?, game: Boolean = false): RouteOnMap {
            val figures = if (game) Navigation(remainingDistanceM = 1_054_000f, remainingTimeS = 209_400f) else Navigation()
            return assertNotNull(manifest.routeOnMap(snapshot(progress = progress).copy(navigation = figures), route, fresh = true))
        }
        assertEquals(WayLength(1600f, 900f), shown(ferry, null).wayLeft, "the whole of it, before the progress is known")
        assertEquals(WayLength(300f, 900f), shown(ferry, sailing).wayLeft)
        assertEquals(WayLength(100f, 900f), shown(ferry, sailing).wayToNextStop)
        assertEquals(WayLength(4_000f, 1_050_000f), shown(ferry, sailing, game = true).wayLeft, "both by the game's count")
        // By train, by both, and where the route data does not say which.
        fun by(train: Float?, game: Boolean = false) = shown(ferry, sailing.copy(trainDistanceM = train), game).wayLeft
        assertEquals(WayLength(300f, trainM = 900f), by(900f))
        assertEquals(WayLength(300f, ferryM = 600f, trainM = 300f), by(300f))
        assertEquals(WayLength(300f, crossingM = 900f), by(null))
        assertEquals(WayLength(4_000f, trainM = 1_050_000f), by(900f, game = true))
        assertEquals(WayLength(4_000f, crossingM = 1_050_000f), by(300f, game = true), "how much of the game's is on which")
        assertEquals(WayLength(100f, trainM = 900f), Way(100f, 900f, 60f, trainM = 899.6f).length)
        // Where the game's parts are not known it stays the one figure there is.
        assertEquals(WayLength(1_054_000f, 0f), shown(ferry, progress, game = true).wayLeft)
        assertEquals(WayLength(1200f, 0f), shown(route(), progress).wayLeft, "no ferry")
        assertNull(shown(route(), progress).wayToNextStop)
    }

    @Test
    fun a_job_is_reached_within_a_yard_of_its_point_and_a_chosen_point_is_not() {
        fun at(remaining: Float, off: Float = 2f, chosen: Boolean = false, arrived: Boolean = false): Boolean {
            val source = if (chosen) DestinationSource.USER else DestinationSource.JOB
            val to = route().copy(destination = Destination(200.0, 50.0, source))
            val snapshot = snapshot(progress = RouteProgress(7, remaining, 10f, off, arrived, ferryDistanceM = 0f))
            return assertNotNull(manifest.routeOnMap(snapshot, to, fresh = true)).arrived
        }
        assertTrue(at(36f))
        assertTrue(at(60f))
        assertFalse(at(61f))
        assertFalse(at(36f, off = 41f), "beside the route, not on it")
        assertFalse(at(36f, chosen = true), "the PC says when a chosen point is reached")
        assertTrue(at(20f, chosen = true, arrived = true))
        assertFalse(assertNotNull(manifest.routeOnMap(snapshot(), route(), fresh = true)).arrived, "no progress yet")
    }

    @Test
    fun the_stops_on_the_way_come_before_the_arrival_and_settle_what_they_are_for() {
        val fuel = RouteVia(4, 100.0, 5.0, "Gas station", "fuel", 1)
        fun shown(vias: List<RouteVia>) =
            assertNotNull(manifest.routeOnMap(snapshot(progress = progress.copy(remainingDistanceM = 20f)), route().copy(vias = vias), fresh = true))
        val led = shown(listOf(fuel, fuel.copy(id = 5, kind = "carwash")))
        assertEquals(4L, led.nextStop?.id)
        assertEquals(manifest.projection.toLonLat(100.0, 5.0), led.nextStop?.at)
        assertEquals(listOf(StopKind.FUEL, null), led.stops.map { it.kind }, "a kind from a newer PC is a plain place")
        assertFalse(led.arrived, "a stop is still ahead")
        assertTrue(led.stopsFor(StopKind.FUEL))
        assertEquals(listOf(TripWarning.FUEL), TripWarning.entries.filter(led::settles))
        val rest = shown(listOf(fuel.copy(kind = "rest")))
        assertEquals(listOf(TripWarning.SLEEP), TripWarning.entries.filter(rest::settles))
        assertTrue(shown(emptyList()).arrived)
    }

    @Test
    fun near_the_end_the_panel_leaves_the_game_figures_for_the_map_ones() {
        fun at(remaining: Float): RouteOnMap {
            val told = snapshot(progress = RouteProgress(7, remaining, 10f, 2f, false, ferryDistanceM = 0f))
                .copy(navigation = Navigation(remainingDistanceM = 900f, remainingTimeS = 60f))
            return assertNotNull(manifest.routeOnMap(told, route(), fresh = true))
        }
        assertEquals(GameFigures(900f, 60f), at(300f).panelGame)
        assertNull(at(299f).panelGame)
        assertNotNull(at(299f).game, "still there for the warnings")
    }

    @Test
    fun nothing_is_drawn_for_another_map_or_a_route_that_is_not_ready() {
        assertNull(manifest.routeOnMap(snapshot(source = "changed-mods"), route(), true))
        assertNull(manifest.routeOnMap(snapshot(source = null), route(), true))
        assertNull(manifest.routeOnMap(null, route(), true))
        assertNull(manifest.routeOnMap(snapshot(), null, true))
        for (status in listOf(RouteStatus.IDLE, RouteStatus.NO_ROUTE, RouteStatus.NO_ROUTE_DATA, RouteStatus.UNKNOWN)) {
            assertNull(manifest.routeOnMap(snapshot(), route(status = status), true), status.name)
        }
        assertNull(manifest.routeOnMap(snapshot(), route(line = listOf(1f, 2f)), true), "one point is no line")
        assertNull(manifest.routeOnMap(snapshot(), route(line = listOf(1f, 2f, 3f)), true), "odd length is damaged")
    }

    @Test
    fun points_outside_the_package_are_left_out_and_never_clamped() {
        val shown = assertNotNull(manifest.routeOnMap(snapshot(), route(line = listOf(0f, 0f, 1.0e7f, 0f, 100f, 0f)), true))
        assertEquals(2, shown.drawn.points.size)
    }

    @Test
    fun progress_counts_only_when_it_is_fresh_and_belongs_to_this_route() {
        assertNull(manifest.routeOnMap(snapshot(progress = progress), route(), fresh = false)!!.progress)
        assertNull(manifest.routeOnMap(snapshot(progress = progress.copy(revision = 6)), route(), true)!!.progress)
        assertNull(manifest.routeOnMap(snapshot(progress = null), route(), true)!!.progress)
    }

    @Test
    fun a_long_press_chooses_a_point_only_on_the_map_the_game_runs() {
        val at = manifest.projection.toLonLat(300.0, -40.0)!!
        val point = assertNotNull(manifest.destinationAt(snapshot(), at.lon, at.lat))
        assertEquals(300.0, point.x, 0.01)
        assertEquals(-40.0, point.z, 0.01)
        assertNull(manifest.destinationAt(snapshot(source = "changed-mods"), at.lon, at.lat))
        assertNull(manifest.destinationAt(null, at.lon, at.lat))
        assertNull(manifest.destinationAt(snapshot(), 170.0, 80.0), "outside the package")
    }

    @Test
    fun distances_and_times_are_rounded_for_reading() {
        assertEquals(DistanceText("450", false), Display.distance(448f))
        assertEquals(DistanceText("0", false), Display.distance(2f))
        assertEquals(DistanceText("12.3", true), inLocale(Locale.US) { Display.distance(12_340f) })
        assertEquals(DistanceText("123", true), Display.distance(123_400f))
        assertEquals(DistanceText("–", false), Display.distance(Float.NaN))
        assertEquals(DurationText(0, 1), Display.duration(1f))
        assertEquals(DurationText(0, 45), Display.duration(2700f))
        assertEquals(DurationText(2, 5), Display.duration(7500f))
        assertEquals(DurationText(0, 0), Display.duration(-3f))
    }

    @Test
    fun a_distance_with_a_decimal_is_written_as_the_language_writes_it() {
        for (tag in listOf("de", "id", "pt-BR")) {
            assertEquals(DistanceText("12,3", true), inLocale(Locale.forLanguageTag(tag)) { Display.distance(12_340f) }, tag)
        }
        assertEquals(DistanceText("12.3", true), inLocale(Locale.ENGLISH) { Display.distance(12_340f) })
    }

    @Test
    fun the_trip_goes_on_from_what_was_driven_before_this_route() {
        fun shown(route: RouteUpdate, progress: RouteProgress? = null) = assertNotNull(manifest.routeOnMap(snapshot(progress = progress), route, fresh = true)).tripShare
        assertNull(shown(route()), "a PC that does not tell of the trip")
        val trip = route().copy(trip = Trip(doneM = 1500f))
        assertEquals(TripShare(0.375f, emptyList()), shown(trip))
        assertEquals(0.7f, assertNotNull(shown(trip, progress)).done, 1e-6f)
        assertEquals(70, assertNotNull(shown(trip, progress.copy(remainingDistanceM = 1199f))).percent)
        assertEquals(99, assertNotNull(shown(trip, progress.copy(remainingDistanceM = 1f))).percent, "not there yet")
        assertEquals(100, assertNotNull(shown(trip, progress.copy(remainingDistanceM = 0f))).percent)
        assertNull(shown(trip.copy(lengthM = 0f, trip = Trip(doneM = 0f))))
    }

    @Test
    fun the_ferries_stand_on_the_trip_where_they_are_on_the_line() {
        // 100 m of road, 300 m of ferry and 100 m of road: a line of 500 m, on a trip that had driven as much before.
        val line = listOf(0f, 0f, 100f, 0f, 100f, 300f, 200f, 300f)
        val ferry = RouteStretch(StretchKind.LINE, 1, 2)
        val route = route(line = line).copy(lengthM = 500f, stretches = listOf(RouteStretch(StretchKind.JUNCTION, 0, 1), ferry), trip = Trip(doneM = 500f))
        val crossing = assertNotNull(manifest.routeOnMap(snapshot(), route, fresh = true)?.tripShare).crossings.single()
        assertEquals(0.6f, crossing.start, 1e-6f)
        assertEquals(0.9f, crossing.endInclusive, 1e-6f)
        val broken = route.copy(stretches = listOf(ferry.copy(lastPoint = 9)))
        assertEquals(emptyList(), assertNotNull(manifest.routeOnMap(snapshot(), broken, fresh = true)?.tripShare).crossings)
    }

    @Test
    fun the_messages_of_the_stream_decode() {
        val ready = decodeStreamEvent(
            """{"type":"navigation.route","revision":3,"status":"ready","line":[0.0,0.0,5.0,5.0],"lengthM":7.0}""",
        ) as StreamEvent.Route
        assertEquals(RouteStatus.READY, ready.route.status)
        assertEquals(true, ready.route.isReady)
        assertEquals(null, ready.route.mode, "a PC that knows no modes")
        val idle = decodeStreamEvent(
            """{"type":"navigation.route","revision":4,"status":"idle","mode":"small_roads","line":[]}""",
        ) as StreamEvent.Route
        assertEquals(NavigationMode.SMALL_ROADS, idle.route.mode)
        assertEquals("{\"kind\":\"fuel\"}", ProtocolJson.encodeToString(NearbyStops.serializer(), NearbyStops(StopKind.FUEL)))
        assertEquals("{\"kind\":\"repair\"}", ProtocolJson.encodeToString(NearbyStops.serializer(), NearbyStops(StopKind.REPAIR)))
        assertEquals("{\"kind\":\"garage\"}", ProtocolJson.encodeToString(NearbyStops.serializer(), NearbyStops(StopKind.GARAGE)))
        assertEquals(
            """{"x":1.0,"z":2.0,"label":"Lyon"}""",
            ProtocolJson.encodeToString(SetDestination.serializer(), SetDestination(1.0, 2.0, "Lyon")),
        )
        val body = ProtocolJson.encodeToString(SetDestination.serializer(), SetDestination(1.5, -2.0))
        assertEquals("""{"x":1.5,"z":-2.0}""", body)
    }
}
