package com.akfaiz.cabpilot.core.guidance

import com.akfaiz.cabpilot.core.domain.Destination
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.ForkSide
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.Position
import com.akfaiz.cabpilot.core.domain.RouteFork
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.RouteStretch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.RouteVia
import com.akfaiz.cabpilot.core.domain.StretchKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceRoute
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceSession
import com.akfaiz.cabpilot.core.domain.guidance.Maneuver
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.domain.guidance.toFirstVia

class GuidanceTest {
    /** A road from [start] along [legs]: each leg is a heading (degrees clockwise from north) and a length, corners rounded. */
    private fun road(start: Pair<Double, Double>, vararg legs: Pair<Double, Double>): List<Pair<Double, Double>> {
        val points = arrayListOf(start)
        var (x, z) = start
        for ((i, leg) in legs.withIndex()) {
            val (heading, length) = leg
            val dx = sin(Math.toRadians(heading))
            val dz = -cos(Math.toRadians(heading))
            val rounded = if (i < legs.size - 1) 20.0 else 0.0
            x += dx * (length - rounded)
            z += dz * (length - rounded)
            points.add(x to z)
            if (i < legs.size - 1) {
                val next = legs[i + 1].first
                val turn = ((next - heading + 540) % 360) - 180
                for (k in 1..8) {
                    val h = Math.toRadians(heading + turn * k / 8.0)
                    x += sin(h) * rounded / 4
                    z += -cos(h) * rounded / 4
                    points.add(x to z)
                }
            }
        }
        return points
    }

    private fun update(
        points: List<Pair<Double, Double>>,
        revision: Long = 1,
        time: Float = 600f,
        stretches: List<RouteStretch>? = null,
    ): RouteUpdate {
        var length = 0.0
        for (i in 1 until points.size) {
            length += hypot(points[i].first - points[i - 1].first, points[i].second - points[i - 1].second)
        }
        return RouteUpdate(
            revision = revision,
            status = RouteStatus.READY,
            destination = Destination(points.last().first, points.last().second, DestinationSource.USER),
            line = points.flatMap { listOf(it.first.toFloat(), it.second.toFloat()) },
            lengthM = length.toFloat(),
            timeS = time,
            stretches = stretches,
        )
    }

    private fun maneuvers(route: RouteUpdate): List<Maneuver> = GuidanceRoute.build(route)!!.maneuvers

    private fun turns(points: List<Pair<Double, Double>>): List<Turn?> = maneuvers(update(points)).map { it.turn }

    @Test
    fun a_right_turn_is_found_where_the_road_bends_and_the_arrival_closes_the_list() {
        val route = update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0))
        val built = assertNotNull(GuidanceRoute.build(route))
        assertEquals(listOf(Turn.RIGHT, null), built.maneuvers.map { it.turn })
        assertEquals(900.0, built.maneuvers[0].atM, 12.0, "at the corner")
        assertEquals(route.lengthM!!.toDouble(), built.totalM, 3.0)
        assertEquals(built.totalM, built.maneuvers.last().atM, 1e-9)
    }

    @Test
    fun left_slight_sharp_and_round_turns_get_their_own_kind() {
        fun turn(heading2: Double) = turns(road(-900.0 to 0.0, 90.0 to 400.0, heading2 to 400.0))[0]
        assertEquals(Turn.LEFT, turn(0.0))
        assertEquals(Turn.RIGHT, turn(180.0))
        assertEquals(Turn.SLIGHT_RIGHT, turn(135.0))
        assertEquals(Turn.SLIGHT_LEFT, turn(45.0))
        assertEquals(Turn.SHARP_LEFT, turn(315.0))
        assertEquals(Turn.SHARP_RIGHT, turn(225.0).let { Turn.of(135.0) }, "by degrees: 135 to the right is sharp")
        assertEquals(Turn.UTURN, Turn.of(-170.0))
    }

    @Test
    fun a_gentle_curve_and_a_straight_road_have_no_turns() {
        val curve = ArrayList<Pair<Double, Double>>()
        var x = -900.0
        var z = 0.0
        for (i in 0..30) {
            curve.add(x to z)
            val h = Math.toRadians(90.0 + i)
            x += sin(h) * 5
            z += -cos(h) * 5
        }
        assertEquals(listOf<Turn?>(null), turns(curve), "the arrival only")
        assertEquals(listOf<Turn?>(null), turns(listOf(-900.0 to 0.0, 900.0 to 0.0)))
    }

    @Test
    fun a_turn_close_to_the_start_is_not_announced_and_two_turns_apart_are_two() {
        assertEquals(listOf<Turn?>(null), turns(road(-900.0 to 0.0, 90.0 to 25.0, 180.0 to 400.0)))
        assertEquals(listOf(Turn.RIGHT, Turn.LEFT, null), turns(road(-900.0 to 0.0, 90.0 to 400.0, 180.0 to 150.0, 90.0 to 400.0)))
    }

    @Test
    fun a_route_that_cannot_be_followed_gives_nothing() {
        assertNull(GuidanceRoute.build(RouteUpdate(1, RouteStatus.IDLE)))
        assertNull(GuidanceRoute.build(update(listOf(0.0 to 0.0, 0.0 to 0.0))))
    }

    @Test
    fun a_truck_is_placed_along_the_route_and_not_when_it_is_far_from_it() {
        val route = assertNotNull(GuidanceRoute.build(update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0))))
        assertEquals(100.0, route.locate(-800.0, 0.0, null)!!, 0.5)
        assertEquals(100.0, route.locate(-800.0, 25.0, null)!!, 0.5, "beside the road")
        assertEquals(1100.0, route.locate(0.0, 200.0, null)!!, 25.0, "on the second leg")
        assertNull(route.locate(-800.0, 500.0, null), "far off")
    }

    @Test
    fun a_route_that_comes_back_along_its_road_does_not_make_the_truck_jump_to_the_other_pass() {
        // Out 500 m and back the same way: a dead end and a turn around.
        val points = listOf(0.0 to 0.0, 500.0 to 0.0, 500.0 to 3.0, 0.0 to 3.0, -300.0 to 3.0)
        val route = assertNotNull(GuidanceRoute.build(update(points)))
        // On the way out, the road at x = 250 is the first pass (250 m along), though the way back is 3 m away.
        assertEquals(250.0, route.locate(250.0, 0.0, 240.0)!!, 1.0)
        // On the way back, near where it was last.
        assertEquals(750.0 + 3.0, route.locate(250.0, 3.0, 745.0)!!, 2.0)
    }

    // ---- turns from the junctions the PC names ----

    @Test
    fun a_split_the_pc_named_is_a_maneuver_unless_a_turn_is_there() {
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 1_000.0 to 0.0, 1_500.0 to 0.0)
        val route = update(line, stretches = emptyList()).copy(
            forks = listOf(RouteFork(2, ForkSide.RIGHT), RouteFork(1, ForkSide.LEFT), RouteFork(9, ForkSide.LEFT), RouteFork(1, ForkSide.UNKNOWN)),
        )
        assertEquals(listOf(Turn.KEEP_LEFT, Turn.KEEP_RIGHT, null), maneuvers(route).map { it.turn })
        assertEquals(500.0, maneuvers(route).first().atM, 0.1)

        val corner = update(cornerLine, stretches = listOf(junction(1, 2))).copy(forks = listOf(RouteFork(1, ForkSide.RIGHT)))
        assertEquals(listOf(Turn.RIGHT, null), maneuvers(corner).map { it.turn }, "the turn says it")
    }

    @Test
    fun the_next_traffic_light_is_told_of_from_500_m_before_it_until_the_truck_is_past() {
        val line = listOf(0.0 to 0.0, 1_000.0 to 0.0, 1_200.0 to 0.0, 3_000.0 to 0.0)
        // An index that is not in the line is left out.
        val session = GuidanceSession().apply { setRoute(update(line, stretches = emptyList()).copy(lights = listOf(1, 2, 9))) }
        fun lightAt(x: Double): Double? {
            session.onSnapshot(snapshot(x, 0.0, 1))
            return assertNotNull(session.state.value).distanceToLightM
        }
        assertNull(lightAt(400.0), "too far to say")
        assertEquals(400.0, lightAt(600.0)!!, 0.5)
        assertEquals(10.0, lightAt(990.0)!!, 0.5)
        assertEquals(190.0, lightAt(1_010.0)!!, 0.5, "the next one")
        assertNull(lightAt(1_210.0), "past the last")
    }

    private fun junction(first: Int, last: Int) = RouteStretch(StretchKind.JUNCTION, first, last)

    /** East along z = 0 to a junction at x -10..0, then south: a right turn inside the junction. */
    private val cornerLine = listOf(-900.0 to 0.0, -10.0 to 0.0, 0.0 to 10.0, 0.0 to 610.0)

    @Test
    fun a_turn_is_taken_where_the_pc_says_the_junction_is() {
        val built = assertNotNull(GuidanceRoute.build(update(cornerLine, stretches = listOf(junction(1, 2)))))
        assertEquals(listOf(Turn.RIGHT, null), built.maneuvers.map { it.turn })
        assertEquals(890.0, built.maneuvers[0].atM, 0.5, "where the junction begins")
    }

    @Test
    fun a_bend_that_is_no_junction_is_no_turn_once_the_pc_names_its_junctions_but_is_one_before() {
        // The same corner, with nothing said: the bend is found as before; with an empty list: plain road.
        assertEquals(listOf(Turn.RIGHT, null), maneuvers(update(cornerLine)).map { it.turn })
        assertEquals(listOf<Turn?>(null), maneuvers(update(cornerLine, stretches = emptyList())).map { it.turn })
    }

    @Test
    fun a_junction_the_road_goes_straight_through_is_not_a_turn() {
        val straight = listOf(-900.0 to 0.0, -10.0 to 0.0, 10.0 to 0.0, 600.0 to 0.0)
        assertEquals(listOf<Turn?>(null), maneuvers(update(straight, stretches = listOf(junction(1, 2)))).map { it.turn })
    }

    @Test
    fun two_junctions_a_few_meters_apart_are_one_turn_and_far_apart_are_two() {
        // East, then south through two junctions 11 m apart: one right turn.
        val near = listOf(-900.0 to 0.0, -12.0 to 0.0, -2.0 to 0.0, 8.0 to 5.0, 8.0 to 15.0, 8.0 to 600.0)
        assertEquals(
            listOf(Turn.RIGHT, null),
            maneuvers(update(near, stretches = listOf(junction(1, 2), junction(3, 4)))).map { it.turn },
        )
    }

    @Test
    fun a_left_and_a_right_a_few_meters_apart_stay_two_turns() {
        // East, left to the north, 15 m on, right to the east again: together the direction does not change.
        val jog = listOf(
            -900.0 to 0.0, -10.0 to 0.0, -3.0 to -3.0, 0.0 to -10.0,
            0.0 to -25.0, 3.0 to -32.0, 10.0 to -35.0, 600.0 to -35.0,
        )
        assertEquals(
            listOf(Turn.LEFT, Turn.RIGHT, null),
            maneuvers(update(jog, stretches = listOf(junction(1, 3), junction(4, 6)))).map { it.turn },
        )
        // The same with no road between the two.
        val tight = listOf(-900.0 to 0.0, -10.0 to 0.0, -3.0 to -3.0, 0.0 to -10.0, 3.0 to -17.0, 10.0 to -20.0, 600.0 to -20.0)
        assertEquals(
            listOf(Turn.LEFT, Turn.RIGHT, null),
            maneuvers(update(tight, stretches = listOf(junction(1, 3), junction(3, 5)))).map { it.turn },
        )
    }

    @Test
    fun junctions_that_reach_far_together_are_not_one() {
        // East, right to the south, 28 m on, right again to the west: 80 m from the first junction to the last.
        val points = listOf(-900.0 to 0.0, -12.0 to 0.0, 0.0 to 12.0, 0.0 to 40.0, 0.0 to 58.0, -12.0 to 70.0, -600.0 to 70.0)
        assertEquals(
            listOf(Turn.RIGHT, Turn.RIGHT, null),
            maneuvers(update(points, stretches = listOf(junction(1, 2), junction(3, 5)))).map { it.turn },
        )
    }

    @Test
    fun a_roundabout_is_one_maneuver_with_its_exit_and_the_voice_names_the_exit() {
        val line = listOf(-900.0 to 0.0, -20.0 to 0.0, 20.0 to 0.0, 600.0 to 0.0)
        val route = update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 2, exit = 2)))
        val built = assertNotNull(GuidanceRoute.build(route))
        assertEquals(listOf(Turn.ROUNDABOUT, null), built.maneuvers.map { it.turn })
        assertEquals(2, built.maneuvers[0].exit)
        val session = GuidanceSession()
        session.setRoute(route)
        val heard = ArrayList<Said>()
        var sequence = 0L
        var x = -900.0
        while (x < -30.0) {
            session.onSnapshot(snapshot(x, 0.0, sequence++))
            session.state.value?.spoken?.let { heard.add(Said(it.turn, it.exit, it.inMeters)) }
            x += 10
        }
        assertEquals(Said(Turn.ROUNDABOUT, 2, 800), heard.first())
        assertEquals(2, session.state.value!!.exit)
    }

    @Test
    fun a_turn_round_is_a_maneuver_and_so_is_boarding_a_ferry_or_train() {
        val line = listOf(-900.0 to 0.0, -100.0 to 0.0, -99.9 to 0.0, 100.0 to 0.0, 600.0 to 0.0)
        val turnRound = update(line, stretches = listOf(RouteStretch(StretchKind.U_TURN, 1, 2)))
        assertEquals(listOf(Turn.UTURN, null), maneuvers(turnRound).map { it.turn })
        fun boarding(train: Boolean?) = maneuvers(update(line, stretches = listOf(RouteStretch(StretchKind.LINE, 1, 3, train = train)))).map { it.turn }
        assertEquals(listOf(Turn.FERRY, null), boarding(train = false))
        assertEquals(listOf(Turn.TRAIN, null), boarding(train = true))
        assertEquals(listOf(Turn.CROSSING, null), boarding(train = null), "an older map does not say which")
        // Two lines end to end are one passage: it is announced once, by the one that is boarded.
        val twice = update(line, stretches = listOf(RouteStretch(StretchKind.LINE, 1, 2, train = false), RouteStretch(StretchKind.LINE, 2, 3, train = true)))
        assertEquals(listOf(Turn.FERRY, null), maneuvers(twice).map { it.turn })
    }

    @Test
    fun boarding_a_ferry_stays_next_until_the_truck_is_over() {
        // 500 m of road, a pier of 100 m and 50 km of sea in one line, then a left turn 200 m after landing.
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 600.0 to 0.0, 50_600.0 to 0.0, 50_800.0 to 0.0, 50_810.0 to -10.0, 50_810.0 to -900.0)
        val stretches = listOf(RouteStretch(StretchKind.LINE, 1, 3, train = false), RouteStretch(StretchKind.JUNCTION, 4, 5))
        val session = GuidanceSession()
        session.setRoute(update(line, stretches = stretches))
        fun at(x: Double): Guidance {
            session.onSnapshot(snapshot(x, 0.0, 1))
            return assertNotNull(session.state.value)
        }
        assertEquals(Turn.FERRY to 100.0, at(400.0).let { it.turn to it.distanceToManeuverM })
        for (x in listOf(505.0, 550.0, 600.0)) assertEquals(Turn.FERRY to 0.0, at(x).let { it.turn to it.distanceToManeuverM }, "at $x on the pier")
        val landed = at(50_600.0)
        assertEquals(Turn.LEFT to 200.0, landed.let { it.turn to it.distanceToManeuverM })
        assertNull(landed.spoken?.inMeters, "the turn is 200 m from the ship: a cue of 300 m would not be true")
    }

    @Test
    fun a_route_from_the_terminal_begins_with_the_ferry() {
        val line = listOf(0.0 to 0.0, 50_000.0 to 0.0, 51_000.0 to 0.0)
        val route = update(line, stretches = listOf(RouteStretch(StretchKind.LINE, 0, 1, train = false)))
        val session = GuidanceSession()
        session.setRoute(route)
        session.onSnapshot(snapshot(0.0, 0.0, 1))
        assertEquals(Turn.FERRY, assertNotNull(session.state.value).turn)
    }

    @Test
    fun a_stretch_whose_points_are_not_on_the_line_is_ignored_not_a_crash() {
        val bad = listOf(
            RouteStretch(StretchKind.JUNCTION, 2, 1),
            RouteStretch(StretchKind.JUNCTION, -1, 2),
            RouteStretch(StretchKind.ROUNDABOUT, 0, 99, exit = 1),
        )
        assertEquals(listOf<Turn?>(null), maneuvers(update(cornerLine, stretches = bad)).map { it.turn })
    }

    // ---- the session ----

    /** What an announcement says, without its key: the words are the app's. */
    private data class Said(val turn: Turn?, val exit: Int, val inMeters: Int?)

    private fun snapshot(x: Double, z: Double, sequence: Long) = TelemetrySnapshot(
        schemaVersion = 1, sessionId = "s", sequence = sequence, timestampMs = sequence, gameStatus = GameStatus.DRIVING,
        game = GameKind.ETS2, vehicle = Vehicle(speedMps = 20f),
        position = Position(x, 0.0, z, 0.0, 0.0, 0.0),
        navigation = Navigation(),
    )

    @Test
    fun the_session_follows_the_truck_and_says_what_comes_next() {
        val session = GuidanceSession()
        session.setRoute(update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0)))
        val seen = ArrayList<Guidance>()
        val heard = ArrayList<Said>()
        var sequence = 0L
        fun drive(x: Double, z: Double) {
            session.onSnapshot(snapshot(x, z, sequence++))
            session.state.value?.let {
                seen.add(it)
                it.spoken?.let { s -> heard.add(Said(s.turn, s.exit, s.inMeters)) }
            }
        }
        var x = -900.0
        while (x < -20.0) { drive(x, 0.0); x += 10 }
        var z = 0.0
        while (z < 590.0) { drive(0.0, z); z += 10 }

        val first = seen.first()
        assertEquals(Turn.RIGHT, first.turn)
        assertEquals(0, first.maneuverIndex)
        assertEquals(2, first.maneuvers)
        assertEquals(900.0, first.distanceToManeuverM, 15.0)
        assertEquals(1500.0, first.remainingM, 25.0)
        assertEquals(600.0 * 1500.0 / 1500.0, first.remainingS, 20.0, "600 s for the whole route")
        val toTurn = seen.filter { it.turn == Turn.RIGHT }.map { it.distanceToManeuverM }
        assertTrue(toTurn.zipWithNext().all { (a, b) -> b <= a + 1.0 }, "$toTurn")
        // After the corner the arrival is what is next.
        val after = seen.filter { it.turn == null }
        assertTrue(after.isNotEmpty(), "the arrival is next after the corner")
        assertTrue(after.last().remainingM < 60.0, "${after.last().remainingM}")
        assertEquals(
            listOf(
                Said(Turn.RIGHT, 0, 800),
                Said(Turn.RIGHT, 0, 300),
                Said(Turn.RIGHT, 0, null),
                Said(null, 0, 300),
                Said(null, 0, null),
            ),
            heard.take(5),
            "$heard",
        )
        // Each is said once.
        assertEquals(heard.size, heard.toSet().size, "$heard")
    }

    @Test
    fun a_route_by_way_of_a_stop_is_guided_to_the_stop_and_not_along_the_way_back() {
        // East to the stop, and back west over the same road.
        val out = listOf(0.0 to 0.0, 400.0 to 0.0, 1000.0 to 0.0)
        val whole = update(out + listOf(400.0 to 0.0, -500.0 to 0.0)).copy(
            forks = listOf(RouteFork(1, ForkSide.LEFT), RouteFork(3, ForkSide.RIGHT)),
            lights = listOf(1, 3),
            vias = listOf(RouteVia(1, 1000.0, 4.0, point = 2)),
        )
        val leg = whole.toFirstVia()
        assertEquals(6, leg.line.size)
        assertEquals(1000f, leg.lengthM!!, 0.5f)
        assertEquals(240f, leg.timeS!!, 0.5f, "its share of the 600 s for 2500 m")
        assertEquals(listOf(1), leg.lights)
        assertEquals(listOf(RouteFork(1, ForkSide.LEFT)), leg.forks)

        val session = GuidanceSession()
        session.setRoute(whole)
        session.onSnapshot(snapshot(700.0, 0.0, 1))
        val guidance = assertNotNull(session.state.value)
        assertEquals(300.0, guidance.remainingM, 1.0)
        assertEquals(300.0, guidance.distanceToManeuverM, 1.0, "the stop is what is next")
        assertNull(guidance.turn)
    }

    @Test
    fun a_route_without_a_reachable_stop_is_guided_whole() {
        val route = update(listOf(0.0 to 0.0, 1000.0 to 0.0))
        assertEquals(route, route.toFirstVia())
        for (point in listOf(null, 0, 2)) {
            val odd = route.copy(vias = listOf(RouteVia(1, 0.0, 0.0, point = point)))
            assertEquals(odd, odd.toFirstVia(), "$point")
        }
    }

    @Test
    fun the_session_is_quiet_while_the_truck_is_off_the_route_and_starts_again_on_a_new_one() {
        val session = GuidanceSession()
        session.setRoute(update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0), revision = 1))
        session.onSnapshot(snapshot(-880.0, 0.0, 1))
        assertEquals(1500.0, assertNotNull(session.state.value).remainingM, 25.0)
        // The same revision again leaves it where it is.
        session.setRoute(update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0), revision = 1))
        assertNotNull(session.state.value)
        session.onSnapshot(snapshot(-880.0, 400.0, 2))
        assertNull(session.state.value, "400 m from the road")
        // The PC sends a new route from the truck: its own start.
        session.setRoute(update(road(-880.0 to 400.0, 90.0 to 300.0), revision = 2))
        assertNull(session.state.value, "nothing until the truck is placed")
        session.onSnapshot(snapshot(-870.0, 400.0, 3))
        assertEquals(290.0, assertNotNull(session.state.value).remainingM, 20.0)
        session.setRoute(RouteUpdate(3, RouteStatus.IDLE))
        assertNull(session.state.value)
    }
}
