package com.akfaiz.cabpilot.core.guidance

import com.akfaiz.cabpilot.core.domain.Destination
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.ForkSide
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.Position
import com.akfaiz.cabpilot.core.domain.RouteFork
import com.akfaiz.cabpilot.core.domain.RouteLane
import com.akfaiz.cabpilot.core.domain.RouteLanes
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.RouteStretch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.RouteVia
import com.akfaiz.cabpilot.core.domain.StretchKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin
import kotlin.math.roundToInt
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceRoute
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceSession
import com.akfaiz.cabpilot.core.domain.guidance.LaneChoice
import com.akfaiz.cabpilot.core.domain.guidance.Maneuver
import com.akfaiz.cabpilot.core.domain.guidance.Then
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.domain.guidance.toFirstVia

class GuidanceTest {
    /** A road from [start] along [legs]: each leg is a heading (degrees clockwise from north) and a length, corners rounded. */
    private fun road(start: Pair<Double, Double>, vararg legs: Pair<Double, Double>): Road {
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
        return Road(points)
    }

    private class Road(val points: List<Pair<Double, Double>>)

    private fun update(
        points: List<Pair<Double, Double>>,
        revision: Long = 1,
        time: Float = 600f,
        stretches: List<RouteStretch> = emptyList(),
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

    /** The junctions of a [road] as the PC names them: where its line changes direction, and by how many degrees. */
    private fun corners(points: List<Pair<Double, Double>>): List<RouteStretch> {
        fun heading(i: Int) = Math.toDegrees(atan2(points[i + 1].first - points[i].first, points[i].second - points[i + 1].second))
        fun change(from: Double, to: Double) = (to - from + 540) % 360 - 180
        val bent = (1 until points.lastIndex).filter { abs(change(heading(it - 1), heading(it))) > 1 }
        val firsts = bent.filter { it - 1 !in bent }
        return firsts.zip(bent.filter { it + 1 !in bent }) { first, last -> junction(first, last, change(heading(first - 1), heading(last))) }
    }

    /** The route along a [road], with its corners named as junctions. */
    private fun update(legs: Road, revision: Long = 1) = update(legs.points, revision, stretches = corners(legs.points))

    private fun maneuvers(route: RouteUpdate): List<Maneuver> = GuidanceRoute.build(route)!!.maneuvers

    private fun turns(road: Road): List<Turn?> = maneuvers(update(road)).map { it.turn }

    @Test
    fun a_right_turn_is_found_at_its_corner_and_the_arrival_closes_the_list() {
        val route = update(road(-900.0 to 0.0, 90.0 to 900.0, 180.0 to 600.0))
        val built = assertNotNull(GuidanceRoute.build(route))
        assertEquals(listOf(Turn.RIGHT, null), built.maneuvers.map { it.turn })
        assertEquals(880.0, built.maneuvers[0].atM, 1.0, "where the corner begins")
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
    fun a_turn_close_to_the_start_or_the_end_is_one_and_two_turns_apart_are_two() {
        assertEquals(listOf(Turn.RIGHT, null), turns(road(-900.0 to 0.0, 90.0 to 25.0, 180.0 to 400.0)))
        assertEquals(listOf(Turn.RIGHT, null), turns(road(-900.0 to 0.0, 90.0 to 400.0, 180.0 to 25.0)))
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

    @Test
    fun a_split_the_pc_named_is_a_maneuver_unless_a_turn_is_there() {
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 1_000.0 to 0.0, 1_500.0 to 0.0)
        val route = update(line, stretches = emptyList()).copy(
            forks = listOf(RouteFork(2, ForkSide.RIGHT), RouteFork(1, ForkSide.LEFT), RouteFork(9, ForkSide.LEFT), RouteFork(1, ForkSide.UNKNOWN)),
        )
        assertEquals(listOf(Turn.KEEP_LEFT, Turn.KEEP_RIGHT, null), maneuvers(route).map { it.turn })
        assertEquals(500.0, maneuvers(route).first().atM, 0.1)

        val corner = update(cornerLine, stretches = listOf(junction(1, 2, 90.0))).copy(forks = listOf(RouteFork(1, ForkSide.RIGHT)))
        assertEquals(listOf(Turn.RIGHT, null), maneuvers(corner).map { it.turn }, "the turn says it")
    }

    @Test
    fun an_exit_is_told_as_one_and_in_place_of_a_slight_turn_to_its_side() {
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 1_000.0 to 0.0, 1_500.0 to 0.0)
        fun turns(degrees: Double?, side: ForkSide) = maneuvers(
            update(line, stretches = listOfNotNull(degrees?.let { junction(1, 2, it) })).copy(forks = listOf(RouteFork(1, side, exit = true))),
        ).map { it.turn }
        assertEquals(listOf(Turn.EXIT_RIGHT, null), turns(null, ForkSide.RIGHT))
        assertEquals(listOf(Turn.EXIT_LEFT, null), turns(null, ForkSide.LEFT))
        assertEquals(listOf(Turn.EXIT_RIGHT, null), turns(45.0, ForkSide.RIGHT))
        assertEquals(listOf(Turn.RIGHT, null), turns(80.0, ForkSide.RIGHT), "a real turn says more")
        assertEquals(listOf(Turn.SLIGHT_LEFT, null), turns(-45.0, ForkSide.RIGHT), "it goes the other way")
    }

    @Test
    fun an_exit_whose_way_off_parts_again_is_told_with_the_side_to_keep_to() {
        val line = listOf(0.0 to 0.0, 1_000.0 to 0.0, 1_050.0 to 0.0, 1_100.0 to 0.0, 3_000.0 to 0.0)
        val route = update(line, stretches = listOf(junction(1, 2, 45.0), junction(2, 3, null))).copy(
            forks = listOf(RouteFork(1, ForkSide.RIGHT, exit = true), RouteFork(2, ForkSide.LEFT)),
        )
        assertEquals(listOf(Turn.EXIT_RIGHT, Turn.KEEP_LEFT, null), maneuvers(route).map { it.turn })
        val session = GuidanceSession().apply { setRoute(route) }
        session.onSnapshot(snapshot(700.0, 0.0, 1))
        assertEquals(Turn.EXIT_RIGHT to Then(Turn.KEEP_LEFT), assertNotNull(session.state.value?.spoken).let { it.turn to it.then })
        session.onSnapshot(snapshot(1_060.0, 0.0, 1))
        assertEquals(Turn.KEEP_LEFT, assertNotNull(session.state.value).turn)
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

    /** East along z = 0, with a point at each of [xs]: the crossings to go straight over are those points. */
    private fun crossings(length: Double, vararg xs: Double): RouteUpdate = update(listOf(0.0 to 0.0) + xs.map { it to 0.0 } + (length to 0.0))
        .copy(forks = xs.indices.map { RouteFork(it + 1, ForkSide.STRAIGHT) })

    /** What is said, and at which x, on the way from [from] to [to] along z = 0. */
    private fun heard(session: GuidanceSession, from: Double, to: Double): List<Pair<Double, Said>> {
        val heard = ArrayList<Pair<Double, Said>>()
        var x = from
        while (x <= to) {
            session.onSnapshot(snapshot(x, 0.0, x.toLong()))
            session.state.value?.spoken?.let { heard.add(x to Said(it.turn, it.exit, it.inMeters)) }
            x += 10
        }
        return heard
    }

    @Test
    fun a_crossing_to_go_straight_over_is_shown_when_near_and_said_and_then_the_turn_is_next_again() {
        // The crossing at 1000 m, and a left turn 220 m after it.
        val line = listOf(0.0 to 0.0, 1_000.0 to 0.0, 1_220.0 to 0.0, 1_230.0 to -10.0, 1_230.0 to -900.0)
        val session = GuidanceSession()
        session.setRoute(update(line, stretches = listOf(junction(2, 3, -90.0))).copy(forks = listOf(RouteFork(1, ForkSide.STRAIGHT))))
        fun at(x: Double): Pair<Turn?, Double> {
            session.onSnapshot(snapshot(x, 0.0, 1))
            return assertNotNull(session.state.value).let { it.turn to it.distanceToManeuverM }
        }
        assertEquals(Turn.LEFT to 620.0, at(600.0), "far from the crossing the turn is what is next")
        assertEquals(Turn.STRAIGHT to 100.0, at(900.0))
        assertEquals(Turn.STRAIGHT to 0.0, at(1_003.0))
        assertEquals(Turn.LEFT to 210.0, at(1_010.0))

        val again = GuidanceSession()
        again.setRoute(update(line, stretches = listOf(junction(2, 3, -90.0))).copy(forks = listOf(RouteFork(1, ForkSide.STRAIGHT))))
        assertEquals(
            listOf(
                700.0 to Said(Turn.STRAIGHT, 0, 300),
                920.0 to Said(Turn.STRAIGHT, 0, null),
                // Due at the same place, said right after it.
                930.0 to Said(Turn.LEFT, 0, 300),
                1_140.0 to Said(Turn.LEFT, 0, null),
            ),
            heard(again, 0.0, 1_210.0),
        )
    }

    @Test
    fun a_crossing_beside_a_turn_or_the_arrival_is_left_to_it() {
        assertEquals(listOf(500.0), GuidanceRoute.build(crossings(1_000.0, 10.0, 500.0, 950.0))!!.straightsM)
        // A right turn at 890 m: too close before it, too close after it, and far enough.
        val line = listOf(-900.0 to 0.0, -110.0 to 0.0, -90.0 to 0.0, -10.0 to 0.0, 0.0 to 10.0, 0.0 to 40.0, 0.0 to 110.0, 0.0 to 610.0)
        val route = update(line, stretches = listOf(junction(3, 4, 90.0))).copy(forks = listOf(1, 2, 5, 6).map { RouteFork(it, ForkSide.STRAIGHT) })
        val built = assertNotNull(GuidanceRoute.build(route))
        assertEquals(listOf(Turn.RIGHT, null), built.maneuvers.map { it.turn }, "a crossing is no maneuver")
        assertEquals(2, built.straightsM.size, "${built.straightsM}")
        assertEquals(790.0, built.straightsM[0], 0.5)
    }

    @Test
    fun of_the_crossings_of_city_blocks_all_are_shown_and_the_first_is_said() {
        val route = crossings(3_000.0, 500.0, 620.0, 740.0, 1_500.0)
        val straight = heard(GuidanceSession().apply { setRoute(route) }, 0.0, 1_490.0).filter { it.second.turn == Turn.STRAIGHT }
        assertEquals(listOf(200.0, 420.0, 1_200.0, 1_420.0), straight.map { it.first })
        val session = GuidanceSession().apply { setRoute(route) }
        session.onSnapshot(snapshot(700.0, 0.0, 1))
        assertEquals(Turn.STRAIGHT to 40.0, assertNotNull(session.state.value).let { it.turn to it.distanceToManeuverM })
    }

    /** What is said to a truck that joins [from] meters before a right turn and drives to it at [speed]: how far before the turn, and what distance is named. */
    private fun heardFrom(from: Int, speed: Float = 10f): List<Pair<Int, Int?>> {
        val session = GuidanceSession()
        session.setRoute(update(listOf(0.0 to 0.0, 5_000.0 to 0.0, 5_010.0 to 10.0, 5_010.0 to 900.0), stretches = listOf(junction(1, 2, 90.0))))
        return (from downTo 0).mapNotNull { toGo ->
            session.onSnapshot(snapshot(5_000.0 - toGo, 0.0, 1, speed))
            assertNotNull(session.state.value).spoken?.let { toGo to it.inMeters }
        }
    }

    @Test
    fun a_device_that_joins_on_the_way_is_told_the_true_distance() {
        assertEquals(listOf(300 to 300, 80 to null), heardFrom(2_000), "nothing is said from farther")
        assertEquals(listOf(300 to 300, 80 to null), heardFrom(520))
        assertEquals(listOf(230 to 250, 80 to null), heardFrom(230))
        assertEquals(listOf(80 to null), heardFrom(150), "right before the next cue nothing is said")
        assertEquals(listOf(30 to null), heardFrom(30))
    }

    @Test
    fun the_last_cue_comes_sooner_to_a_fast_truck_and_nothing_is_said_again_when_it_slows_down() {
        assertEquals(listOf(300 to 300, 150 to null), heardFrom(2_000, speed = 25f))
        assertEquals(160 to null, heardFrom(2_000, speed = 60f).last())
        val session = GuidanceSession()
        session.setRoute(update(cornerLine, stretches = listOf(junction(1, 2, 90.0))))
        fun at(toGo: Double, speed: Float) = session.run {
            onSnapshot(snapshot(-10.0 - toGo, 0.0, 1, speed))
            assertNotNull(state.value).spoken != null
        }
        assertEquals(listOf(true, true, false, false), listOf(at(300.0, 25f), at(150.0, 25f), at(140.0, 5f), at(79.0, 5f)))
    }

    @Test
    fun a_turn_close_behind_another_is_told_with_it() {
        /** A right turn at 1000 m and then a left one, [apart] meters after the first is done. */
        fun session(apart: Double): GuidanceSession {
            val z = 10.0 + apart
            val line = listOf(0.0 to 0.0, 1_000.0 to 0.0, 1_010.0 to 10.0, 1_010.0 to z, 1_020.0 to z + 10, 2_000.0 to z + 10)
            return GuidanceSession().apply { setRoute(update(line, stretches = listOf(junction(1, 2, 90.0), junction(3, 4, -90.0)))) }
        }
        val near = session(50.0)
        val said = ArrayList<Pair<Int?, Then?>>()
        val shown = (100..1_000 step 10).associateWith { x ->
            near.onSnapshot(snapshot(x.toDouble(), 0.0, 1))
            assertNotNull(near.state.value).also { it.spoken?.let { s -> said.add(s.inMeters to s.then) } }.then
        }
        val left = Then(Turn.LEFT)
        assertEquals(listOf<Pair<Int?, Then?>>(300 to left, null to left), said)
        assertEquals(listOf(null, left, left), listOf(400, 500, 1_000).map { shown[it] })
        // Past the first the second is what is next, and the arrival is nothing to add.
        near.onSnapshot(snapshot(1_010.0, 30.0, 1))
        assertEquals(Turn.LEFT to null, assertNotNull(near.state.value).let { it.turn to it.then })
        val far = session(150.0)
        far.onSnapshot(snapshot(950.0, 0.0, 1))
        assertNull(assertNotNull(far.state.value).then)
    }

    private fun lane(used: Boolean, vararg ways: LaneWay) = RouteLane(ways.toList(), used)

    /** Two lanes that go on and one that leaves to the right. */
    private val exitOnTheRight = listOf(lane(true, LaneWay.THROUGH), lane(true, LaneWay.THROUGH), lane(false, LaneWay.SLIGHT_RIGHT))
    private val turnLeft = listOf(lane(true, LaneWay.LEFT), lane(false, LaneWay.THROUGH), lane(false, LaneWay.THROUGH))
    private val leftTwo = listOf(lane(true, LaneWay.THROUGH), lane(true, LaneWay.THROUGH), lane(false, LaneWay.RIGHT))

    /** East, past an exit at 1000 m and over a crossing at 2000 m, and left at 3000 m through two junctions 20 m apart. */
    private val withLanes = update(
        listOf(0.0 to 0.0, 1_000.0 to 0.0, 2_000.0 to 0.0, 3_000.0 to 0.0, 3_010.0 to 0.0, 3_030.0 to 0.0, 3_040.0 to -10.0, 3_040.0 to -900.0),
        stretches = listOf(junction(3, 6, -90.0)),
    ).copy(
        forks = listOf(RouteFork(2, ForkSide.STRAIGHT)),
        lanes = listOf(RouteLanes(1, exitOnTheRight), RouteLanes(2, leftTwo), RouteLanes(3, leftTwo), RouteLanes(5, turnLeft)),
    )

    private data class Shown(val turn: Turn?, val inM: Double, val lanes: List<RouteLane>)

    @Test
    fun lanes_are_shown_with_the_turn_the_crossing_and_the_exit_passed_they_belong_to() {
        val session = GuidanceSession().apply { setRoute(withLanes) }
        fun at(x: Double): Shown {
            session.onSnapshot(snapshot(x, 0.0, 1))
            return assertNotNull(session.state.value).let { Shown(it.turn, it.distanceToManeuverM, it.lanes) }
        }
        assertEquals(Shown(Turn.LEFT, 2_350.0, emptyList()), at(650.0), "nothing is near")
        assertEquals(Shown(Turn.STRAIGHT, 250.0, exitOnTheRight), at(750.0))
        assertEquals(Shown(Turn.LEFT, 1_900.0, emptyList()), at(1_100.0), "past the exit")
        assertEquals(Shown(Turn.STRAIGHT, 200.0, leftTwo), at(1_800.0))
        assertEquals(Shown(Turn.LEFT, 600.0, emptyList()), at(2_400.0))
        // Of the two junctions the turn is made of, the lanes that show the turn.
        assertEquals(Shown(Turn.LEFT, 450.0, turnLeft), at(2_550.0))
    }

    @Test
    fun lanes_are_said_once_for_a_turn_and_a_crossing_and_not_at_an_exit_passed() {
        val session = GuidanceSession().apply { setRoute(withLanes) }
        val heard = ArrayList<Triple<Turn?, Int?, LaneChoice?>>()
        for (x in 0..2_990 step 10) {
            session.onSnapshot(snapshot(x.toDouble(), 0.0, x.toLong()))
            session.state.value?.spoken?.let { heard.add(Triple(it.turn, it.inMeters, it.lanes)) }
        }
        assertEquals(
            listOf<Triple<Turn?, Int?, LaneChoice?>>(
                Triple(Turn.STRAIGHT, 300, LaneChoice(LaneChoice.Side.LEFT, 2)),
                Triple(Turn.STRAIGHT, null, null),
                Triple(Turn.LEFT, 300, LaneChoice(LaneChoice.Side.LEFT, 1)),
                Triple(Turn.LEFT, null, null),
            ),
            heard,
        )
    }

    @Test
    fun a_turn_on_a_short_road_names_its_lanes_in_the_one_announcement_it_has() {
        val line = listOf(0.0 to 0.0, 200.0 to 0.0, 210.0 to -10.0, 210.0 to -600.0)
        val route = update(line, stretches = listOf(junction(1, 2, -90.0))).copy(lanes = listOf(RouteLanes(1, turnLeft)))
        val session = GuidanceSession().apply { setRoute(route) }
        session.onSnapshot(snapshot(130.0, 0.0, 1))
        assertEquals(LaneChoice(LaneChoice.Side.LEFT, 1), assertNotNull(session.state.value?.spoken).lanes)
    }

    @Test
    fun lanes_that_only_bear_to_one_side_say_so_and_those_of_a_newer_server_do_no_harm() {
        val right = listOf(lane(false, LaneWay.SLIGHT_LEFT), lane(true, LaneWay.SLIGHT_RIGHT, LaneWay.UNKNOWN))
        val route = update(listOf(0.0 to 0.0, 1_000.0 to 0.0, 3_000.0 to 0.0)).copy(
            lanes = listOf(RouteLanes(1, right), RouteLanes(9, right), RouteLanes(2, listOf(lane(false, LaneWay.LEFT)))),
        )
        val session = GuidanceSession().apply { setRoute(route) }
        session.onSnapshot(snapshot(900.0, 0.0, 1))
        val shown = assertNotNull(session.state.value)
        assertEquals(Turn.KEEP_RIGHT, shown.turn)
        assertEquals(listOf(LaneWay.SLIGHT_RIGHT), shown.lanes[1].ways)
        assertNull(shown.spoken)
    }

    @Test
    fun lanes_are_named_by_the_side_they_are_on_when_they_lie_together() {
        fun choice(vararg used: Boolean) = LaneChoice.of(used.map { lane(it, LaneWay.THROUGH) })
        assertEquals(LaneChoice(LaneChoice.Side.LEFT, 2), choice(true, true, false))
        assertEquals(LaneChoice(LaneChoice.Side.RIGHT, 1), choice(false, false, true))
        assertEquals(LaneChoice(LaneChoice.Side.MIDDLE, 2), choice(false, true, true, false))
        assertEquals(LaneChoice(LaneChoice.Side.MIDDLE, 1), choice(false, true, false))
        assertNull(choice(false, true, false, false), "either of two could be the middle one")
        assertNull(choice(false, false, true, false))
        assertNull(choice(true, false, true))
        assertNull(choice(true, true))
        assertNull(choice(false, false))
        assertNull(choice())
    }

    /** Out of a gate at the origin and left onto a road, 500 m along it, and right into another gate, both turns inside the first and last 20 m. */
    private val gates = listOf(0.0 to 0.0, 0.0 to -10.0, -10.0 to -20.0, -20.0 to -20.0, -480.0 to -20.0, -490.0 to -20.0, -500.0 to -30.0, -500.0 to -40.0)

    @Test
    fun the_turns_out_of_a_gate_and_into_one_are_told_though_the_route_begins_and_ends_with_them() {
        val built = assertNotNull(GuidanceRoute.build(update(gates, stretches = listOf(junction(0, 3, -90.0), junction(4, 7, 90.0)))))
        assertEquals(listOf(Turn.LEFT, Turn.RIGHT, null), built.maneuvers.map { it.turn })
        assertEquals(0.0, built.maneuvers[0].atM)
    }

    @Test
    fun a_truck_in_a_yard_is_told_the_turn_at_the_gate_with_the_way_there() {
        val session = GuidanceSession()
        session.setRoute(update(gates, stretches = listOf(junction(0, 3, -90.0), junction(4, 7, 90.0))))
        session.onSnapshot(snapshot(0.0, 45.0, 1))
        val inside = assertNotNull(session.state.value)
        assertEquals(Turn.LEFT to 45.0, inside.turn to inside.distanceToManeuverM)
        assertEquals(Turn.LEFT to null, assertNotNull(inside.spoken).let { it.turn to it.inMeters }, "said at once, with no distance")
        session.onSnapshot(snapshot(0.0, 20.0, 2))
        assertNull(assertNotNull(session.state.value).spoken, "once")
        session.onSnapshot(snapshot(-100.0, -20.0, 3))
        assertEquals(Turn.RIGHT, assertNotNull(session.state.value).turn)
    }

    /** Out of a gate at the origin to a road north of the yard, right onto it and right again down past the fence, 150 m east of the gate. */
    private val pastTheFence = listOf(0.0 to 0.0, 0.0 to -20.0, 10.0 to -30.0, 140.0 to -30.0, 150.0 to -20.0, 150.0 to 400.0)

    private fun pastTheFence(revision: Long) = update(pastTheFence, revision, stretches = listOf(junction(1, 2, 90.0), junction(3, 4, 90.0)))

    @Test
    fun a_truck_deep_in_a_yard_is_guided_to_the_gate_and_not_from_the_road_beyond_the_fence() {
        val session = GuidanceSession().apply { setRoute(pastTheFence(1)) }
        val heard = ArrayList<Said>()
        fun at(x: Double, z: Double): Guidance {
            session.onSnapshot(snapshot(x, z, 1))
            return assertNotNull(session.state.value).also { it.spoken?.let { s -> heard.add(Said(s.turn, s.exit, s.inMeters)) } }
        }
        val deep = at(-100.0, 200.0)
        assertEquals(Turn.RIGHT, deep.turn)
        assertEquals(hypot(100.0, 200.0) + 20.0, deep.distanceToManeuverM, 1.0, "to the gate, and 20 m on to the junction")
        // 25 m from the road beyond the fence, 160 m from the gate.
        val beside = at(125.0, 100.0)
        assertEquals(0, beside.maneuverIndex)
        assertEquals(hypot(125.0, 100.0) + 20.0, beside.distanceToManeuverM, 1.0)
        at(0.0, 30.0)
        assertEquals(listOf(Said(Turn.RIGHT, 0, null)), heard, "once, when it is near")
        // On the route it is followed as ever.
        assertEquals(1, at(100.0, -30.0).maneuverIndex)
        assertNull(at(150.0, 100.0).turn, "the arrival")
    }

    @Test
    fun the_same_route_sent_again_before_the_truck_is_on_it_is_not_said_twice() {
        val session = GuidanceSession().apply { setRoute(pastTheFence(1)) }
        session.onSnapshot(snapshot(0.0, 40.0, 1))
        assertNotNull(assertNotNull(session.state.value).spoken)
        session.setRoute(null)
        session.setRoute(pastTheFence(2))
        session.onSnapshot(snapshot(0.0, 35.0, 2))
        assertNull(assertNotNull(session.state.value).spoken)
        // Another route is.
        session.setRoute(update(gates, 3, stretches = listOf(junction(0, 3, -90.0), junction(4, 7, 90.0))))
        session.onSnapshot(snapshot(0.0, 35.0, 3))
        assertNotNull(assertNotNull(session.state.value).spoken)
    }

    @Test
    fun a_truck_that_goes_elsewhere_than_to_the_route_is_not_guided() {
        val session = GuidanceSession().apply { setRoute(pastTheFence(1)) }
        session.onSnapshot(snapshot(-100.0, 0.0, 1))
        assertNotNull(session.state.value)
        session.onSnapshot(snapshot(-150.0, 0.0, 2))
        assertNull(session.state.value, "45 m farther than it was")
        // One that is far from where the route begins is somewhere along it, or not on it.
        val far = GuidanceSession().apply { setRoute(pastTheFence(1)) }
        far.onSnapshot(snapshot(-600.0, 0.0, 1))
        assertNull(far.state.value)
    }

    /** A junction where the PC says the route turns by [degrees], or goes straight on. */
    private fun junction(first: Int, last: Int, degrees: Double? = null) =
        RouteStretch(StretchKind.JUNCTION, first, last, bendRad = degrees?.let(Math::toRadians)?.toFloat())

    /** East along z = 0 to a junction at x -10..0, then south: a right turn inside the junction. */
    private val cornerLine = listOf(-900.0 to 0.0, -10.0 to 0.0, 0.0 to 10.0, 0.0 to 610.0)

    @Test
    fun a_turn_is_taken_where_the_pc_says_the_junction_is() {
        val built = assertNotNull(GuidanceRoute.build(update(cornerLine, stretches = listOf(junction(1, 2, 90.0)))))
        assertEquals(listOf(Turn.RIGHT, null), built.maneuvers.map { it.turn })
        assertEquals(890.0, built.maneuvers[0].atM, 0.5, "where the junction begins")
    }

    @Test
    fun a_bend_that_is_no_junction_is_no_turn() {
        assertEquals(listOf<Turn?>(null), maneuvers(update(cornerLine)).map { it.turn })
    }

    @Test
    fun a_junction_the_pc_gives_no_bend_is_not_a_turn() {
        assertEquals(listOf<Turn?>(null), maneuvers(update(cornerLine, stretches = listOf(junction(1, 2)))).map { it.turn })
    }

    @Test
    fun how_a_turn_goes_is_as_the_pc_says_and_not_as_the_thinned_line_does() {
        fun turn(degrees: Double) = maneuvers(update(cornerLine, stretches = listOf(junction(1, 2, degrees))))[0].turn
        assertEquals(listOf(Turn.SLIGHT_LEFT, Turn.SHARP_RIGHT, Turn.UTURN), listOf(-31.0, 120.0, -175.0).map(::turn))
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
        assertEquals(Said(Turn.ROUNDABOUT, 2, 300), heard.first())
        assertEquals(2, session.state.value!!.exit)
    }

    @Test
    fun a_roundabout_shows_and_names_the_lanes_it_is_entered_by() {
        val line = listOf(-900.0 to 0.0, -20.0 to 0.0, 20.0 to 0.0, 50.0 to 0.0, 600.0 to 0.0)
        // Those of a junction right behind it are not for the roundabout.
        val route = update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 2, exit = 3)))
            .copy(lanes = listOf(RouteLanes(1, turnLeft), RouteLanes(3, exitOnTheRight)))
        val built = assertNotNull(GuidanceRoute.build(route))
        assertEquals(turnLeft, built.maneuvers[0].lanes)
        assertEquals(emptyList(), assertNotNull(GuidanceRoute.build(route.copy(lanes = route.lanes.drop(1)))).maneuvers[0].lanes)
        val session = GuidanceSession()
        session.setRoute(route)
        val heard = ArrayList<LaneChoice?>()
        for ((sequence, x) in (-900..-30 step 10).withIndex()) {
            session.onSnapshot(snapshot(x.toDouble(), 0.0, sequence.toLong()))
            session.state.value?.spoken?.let { heard.add(it.lanes) }
        }
        assertEquals(listOf(LaneChoice(LaneChoice.Side.LEFT, 1), null), heard)
        assertEquals(turnLeft, session.state.value!!.lanes)
    }

    @Test
    fun a_roundabout_stays_next_until_the_truck_is_off_it() {
        // Entered at 500 m and left at 600 m, with a turn 200 m behind it.
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 600.0 to 0.0, 800.0 to 0.0, 830.0 to 30.0, 830.0 to 600.0)
        val route = update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 2, exit = 2), junction(3, 4, 90.0)))
        val session = GuidanceSession()
        session.setRoute(route)
        val spoken = ArrayList<Pair<Int, Turn?>>()
        fun at(x: Int): Triple<Turn?, Int, Int> {
            session.onSnapshot(snapshot(x.toDouble(), 0.0, x.toLong()))
            val now = assertNotNull(session.state.value)
            now.spoken?.let { spoken.add(x to it.turn) }
            return Triple(now.turn, now.exit, now.distanceToManeuverM.roundToInt())
        }
        val seen = (450..620 step 10).associateWith(::at)
        assertEquals(Triple(Turn.ROUNDABOUT, 2, 50), seen[450])
        assertEquals(Triple(Turn.ROUNDABOUT, 2, 0), seen[500])
        assertEquals(Triple(Turn.ROUNDABOUT, 2, 90), seen[510], "on it the way to the exit")
        assertEquals(Triple(Turn.ROUNDABOUT, 2, 0), seen[600])
        assertEquals(Triple(Turn.RIGHT, 0, 190), seen[610])
        assertEquals(listOf(450 to Turn.ROUNDABOUT), spoken.filter { it.first <= 600 }, "nothing is said on it")
        // A route that ends right behind a roundabout still comes to its end.
        session.setRoute(update(line.take(3) + (610.0 to 0.0), stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 2))).copy(revision = 99))
        assertEquals(null, at(609).first)
    }

    /** Where on a roundabout entered at 500 m and left at [off] meters the driver is told to leave it, at [speed]. */
    private fun toldToLeave(off: Double, speed: Float): List<Int> {
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, off to 0.0, 620.0 to 0.0, 1_500.0 to 0.0)
        val session = GuidanceSession()
        session.setRoute(update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 3, exit = 2, offPoint = 2))))
        return (0..1_000).filter { x ->
            session.onSnapshot(snapshot(x.toDouble(), 0.0, x.toLong(), speed))
            assertNotNull(session.state.value).spoken?.leaveNow == true
        }
    }

    @Test
    fun on_a_roundabout_the_driver_is_told_once_right_before_its_exit_to_leave() {
        assertEquals(listOf(584), toldToLeave(600.0, speed = 8f), "2 s before it")
        assertEquals(listOf(588), toldToLeave(600.0, speed = 0f), "never nearer than 12 m")
        assertEquals(listOf(575), toldToLeave(600.0, speed = 30f), "never farther than 25 m")
        assertEquals(emptyList(), toldToLeave(520.0, speed = 8f), "left as soon as it is entered")
    }

    @Test
    fun a_device_that_joins_on_a_roundabout_hears_nothing_of_it_after_the_word_to_leave() {
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 600.0 to 0.0, 620.0 to 0.0, 1_500.0 to 0.0)
        val session = GuidanceSession()
        session.setRoute(update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 3, exit = 2, offPoint = 2))))
        val said = (590..620).mapNotNull { x ->
            session.onSnapshot(snapshot(x.toDouble(), 0.0, x.toLong()))
            assertNotNull(session.state.value).spoken?.leaveNow
        }
        assertEquals(listOf(true), said)
    }

    @Test
    fun a_junction_stays_next_until_the_truck_is_through_it() {
        /** What the card says at each of [xs] on a road east, with [route]. */
        fun turns(route: RouteUpdate, xs: IntProgression): Map<Int, Pair<Turn?, Int>> {
            val session = GuidanceSession()
            session.setRoute(route)
            return xs.associateWith { x ->
                session.onSnapshot(snapshot(x.toDouble(), 0.0, x.toLong()))
                assertNotNull(session.state.value).let { it.turn to it.distanceToManeuverM.roundToInt() }
            }
        }
        // A turn of 45 degrees over 40 m, seen on the part of it that still runs east; then a crossing gone straight over
        // and a split, each a junction of 40 m; and an interchange of 300 m, of which only the beginning counts.
        val turn = update(
            listOf(0.0 to 0.0, 500.0 to 0.0, 530.0 to 0.0, 540.0 to 10.0, 900.0 to 370.0),
            stretches = listOf(junction(1, 3, 45.0)),
        )
        val turned = turns(turn, 490..530 step 10)
        assertEquals(Turn.SLIGHT_RIGHT to 10, turned[490])
        assertEquals(Turn.SLIGHT_RIGHT to 0, turned[530], "still in it")

        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 540.0 to 0.0, 800.0 to 0.0, 1100.0 to 0.0, 2000.0 to 0.0)
        for (side in listOf(ForkSide.STRAIGHT, ForkSide.LEFT)) {
            val named = if (side == ForkSide.LEFT) Turn.KEEP_LEFT else Turn.STRAIGHT
            val route = update(line, stretches = listOf(junction(1, 2), junction(3, 4)))
                .copy(forks = listOf(RouteFork(1, side), RouteFork(3, side)))
            val seen = turns(route, 490..900 step 10)
            assertEquals(named to 0, seen[540])
            assertEquals(named to 250, seen[550], "the next one")
            assertEquals(named to 0, seen[860])
            assertEquals(null to 1130, seen[870], "not to the end of the interchange")
        }
    }

    @Test
    fun of_the_arrows_of_a_roundabout_the_one_the_route_takes_is_known() {
        val every = listOf(
            lane(false, LaneWay.LEFT),
            lane(true, LaneWay.SHARP_LEFT, LaneWay.LEFT, LaneWay.THROUGH),
            lane(true, LaneWay.LEFT, LaneWay.THROUGH, LaneWay.RIGHT),
        )
        fun arrow(degrees: Double, lanes: List<RouteLane> = every): LaneWay? {
            val line = listOf(-900.0 to 0.0, -20.0 to 0.0, 20.0 to 0.0, 600.0 to 0.0)
            val bend = Math.toRadians(degrees).toFloat()
            val route = update(line, stretches = listOf(RouteStretch(StretchKind.ROUNDABOUT, 1, 2, exit = 2, bendRad = bend)))
            val session = GuidanceSession()
            session.setRoute(route.copy(lanes = listOf(RouteLanes(1, lanes))))
            session.onSnapshot(snapshot(-200.0, 0.0, 1))
            return assertNotNull(session.state.value).arrow
        }
        assertEquals(LaneWay.LEFT, arrow(-90.0))
        assertEquals(LaneWay.THROUGH, arrow(0.0))
        // A road that bends as much as a slight turn, where there is no such arrow; and one to the right, which only one
        // of the lanes to use has.
        assertEquals(LaneWay.THROUGH, arrow(-34.0))
        assertEquals(LaneWay.THROUGH, arrow(90.0))
        assertEquals(null, arrow(0.0, lanes = emptyList()))
    }

    @Test
    fun a_turn_round_is_a_maneuver_and_so_is_boarding_a_ferry_or_train() {
        val line = listOf(-900.0 to 0.0, -100.0 to 0.0, -99.9 to 0.0, 100.0 to 0.0, 600.0 to 0.0)
        val turnRound = update(line, stretches = listOf(RouteStretch(StretchKind.U_TURN, 1, 2)))
        assertEquals(listOf(Turn.UTURN, null), maneuvers(turnRound).map { it.turn })
        fun boarding(train: Boolean?) = maneuvers(update(line, stretches = listOf(RouteStretch(StretchKind.LINE, 1, 3, train = train)))).map { it.turn }
        assertEquals(listOf(Turn.FERRY, null), boarding(train = false))
        assertEquals(listOf(Turn.TRAIN, null), boarding(train = true))
        assertEquals(listOf(Turn.CROSSING, null), boarding(train = null), "the route data does not say which")
        // Two lines end to end are one passage: it is announced once, by the one that is boarded.
        val twice = update(line, stretches = listOf(RouteStretch(StretchKind.LINE, 1, 2, train = false), RouteStretch(StretchKind.LINE, 2, 3, train = true)))
        assertEquals(listOf(Turn.FERRY, null), maneuvers(twice).map { it.turn })
    }

    @Test
    fun boarding_a_ferry_stays_next_until_the_truck_is_over() {
        // 500 m of road, a pier of 100 m and 50 km of sea in one line, then a left turn 200 m after landing.
        val line = listOf(0.0 to 0.0, 500.0 to 0.0, 600.0 to 0.0, 50_600.0 to 0.0, 50_800.0 to 0.0, 50_810.0 to -10.0, 50_810.0 to -900.0)
        val stretches = listOf(RouteStretch(StretchKind.LINE, 1, 3, train = false), junction(4, 5, -90.0))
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

    /** Slow enough, unless told otherwise, for the last cue to come at 80 m. */
    private fun snapshot(x: Double, z: Double, sequence: Long, speed: Float = 10f) = TelemetrySnapshot(
        schemaVersion = 1, sessionId = "s", sequence = sequence, timestampMs = sequence, gameStatus = GameStatus.DRIVING,
        game = GameKind.ETS2, vehicle = Vehicle(speedMps = speed),
        position = Position(x, 0.0, z, 0.0),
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
        assertEquals(880.0, first.distanceToManeuverM, 1.0)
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
                Said(Turn.RIGHT, 0, 300),
                Said(Turn.RIGHT, 0, null),
                Said(null, 0, 300),
                Said(null, 0, null),
            ),
            heard.take(4),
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
            lanes = listOf(RouteLanes(1, exitOnTheRight), RouteLanes(2, exitOnTheRight), RouteLanes(3, exitOnTheRight)),
            vias = listOf(RouteVia(1, 1000.0, 4.0, point = 2)),
        )
        val leg = whole.toFirstVia()
        assertEquals(6, leg.line.size)
        assertEquals(1000f, leg.lengthM!!, 0.5f)
        assertEquals(240f, leg.timeS!!, 0.5f, "its share of the 600 s for 2500 m")
        assertEquals(listOf(1), leg.lights)
        assertEquals(listOf(1), leg.lanes.map { it.point }, "at the stop the way on is another route")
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
