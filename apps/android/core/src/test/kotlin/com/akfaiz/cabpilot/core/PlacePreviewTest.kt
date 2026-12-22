package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.FoundStop
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewSubject

class PlacePreviewTest {
    private val stops = listOf(
        FoundStop(1700.0, 5.0, 600f, 48f, Way(740f, 0f, 48f)),
        FoundStop(900.0, 5.0, 200f, 80f),
        FoundStop(3000.0, 9.0, 1900f, 150f),
    )

    @Test
    fun the_stops_are_shown_in_the_order_the_pc_ranked_them_and_stepping_stops_at_the_ends() {
        var preview = PlacePreview.ofStops(StopKind.FUEL, stops)!!
        assertEquals(1700.0, preview.current.x)
        assertFalse(preview.hasPrevious)
        assertTrue(preview.hasNext)
        assertEquals(preview, preview.previous(), "nothing before the first")

        preview = preview.next().next()
        assertEquals(3000.0, preview.current.x)
        assertFalse(preview.hasNext)
        assertEquals(preview, preview.next(), "nothing after the last")
        assertEquals(900.0, preview.previous().current.x)
    }

    @Test
    fun no_stops_make_no_preview() {
        assertNull(PlacePreview.ofStops(StopKind.REST, emptyList()))
    }

    @Test
    fun a_stop_keeps_its_kind_and_time_and_a_pressed_point_has_no_name() {
        val stop = PlacePreview.ofStops(StopKind.REPAIR, stops)!!.current
        assertEquals(PreviewSubject.Stop(StopKind.REPAIR, 48f), stop.subject)
        assertEquals(Way(740f, 0f, 48f), stop.way, "by road, not in a straight line")
        assertNull(PlacePreview.ofStops(StopKind.REPAIR, stops)!!.next().current.way, "an older PC does not say")
        assertNull(stop.label, "a stop is led to without a name of its own")

        val point = PlacePreview.ofPoint(12.5, -3.0)
        assertEquals(1, point.items.size)
        assertEquals(PreviewSubject.Point, point.current.subject)
        assertNull(point.current.way)
        assertNull(point.current.label)
    }

    @Test
    fun a_pressed_point_says_how_far_it_is_once_the_pc_has_said() {
        val way = Way(3260f, 2650f, 306f)
        val point = PlacePreview.ofPoint(1.0, 2.0)
        assertEquals(way, point.withWay(1.0, 2.0, way).current.way)
        assertEquals(point, point.withWay(9.0, 9.0, way), "the answer for a point pressed before this one")
    }

    @Test
    fun what_a_place_is_near_is_kept_on_that_place_only() {
        val two = PlacePreview.ofStops(StopKind.FUEL, listOf(FoundStop(1.0, 2.0, 10f, 5f), FoundStop(3.0, 4.0, 20f, 9f)))!!
        val lyon = Whereabouts("Lyon", "France", 1200f)
        val told = two.withNear(3.0, 4.0, lyon)
        assertNull(told.items[0].near)
        assertEquals(lyon, told.items[1].near)
        assertEquals(two.index, told.index)
        assertEquals(two, two.withNear(9.0, 9.0, lyon), "a place that is no longer shown is left alone")
    }

    @Test
    fun a_found_place_is_led_to_under_the_name_a_search_gives_it() {
        val depot = PlacePreview.ofPlace(FoundPlace("Stokes", "Lyon", 2500.0, 6.0, 2400f, Way(2900f, 0f, 200f))).current
        assertEquals("Stokes, Lyon", depot.label)
        assertEquals(2900f, depot.way?.roadM)
        assertEquals("Lyon", PlacePreview.ofPlace(FoundPlace("Lyon", null, 2500.0, 6.0)).current.label)
    }
}
