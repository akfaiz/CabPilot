package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.MercatorProjection
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.RangeRings
import kotlin.math.hypot
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class RangeRingsTest {
    @Test
    fun theRingsAreRoundDistancesThatGrowAsTheMapGoesFurtherOut() {
        assertEquals(listOf(50.0, 100.0), RangeRings.radii(Display.STREET_ZOOM, UnitSystem.METRIC))
        assertEquals(listOf(100.0, 200.0), RangeRings.radii(Display.OPEN_ROAD_ZOOM, UnitSystem.METRIC))
        assertEquals(listOf(200.0, 500.0), RangeRings.radii(14.5, UnitSystem.METRIC))
        val feet = RangeRings.radii(Display.STREET_ZOOM, UnitSystem.IMPERIAL).map { it / 0.3048 }
        assertEquals(100.0, feet[0], 1e-9)
        assertEquals(200.0, feet[1], 1e-9)
    }

    @Test
    fun thereAreTwoRingsAtAnyZoom() {
        for (units in UnitSystem.entries) for (zoom in listOf(0.0, 22.0)) {
            val (nearer, farther) = RangeRings.radii(zoom, units)
            assertTrue(nearer < farther)
        }
    }

    /** Each place of an arc is as far from the truck as it says, in game meters, and lies ahead of it. */
    @Test
    fun anArcIsAsFarAsItSaysAndAheadOfTheTruck() {
        val map = MercatorProjection("cabpilot-mercator-v1", originX = -100_000.0, originZ = -100_000.0, span = 200_000.0)
        val at = map.toLonLat(30_000.0, -60_000.0)!!
        // East, which is where x grows.
        val truck = LiveMarker(at.lon, at.lat, bearingDegrees = 90.0)
        val arc = RangeRings.arc(truck, 200.0).map { map.fromLonLat(it.lon, it.lat)!! }
        for (place in arc) {
            assertEquals(200.0, hypot(place.x - 30_000.0, place.z + 60_000.0), 1e-3)
            assertTrue(place.x > 30_000.0)
        }
        assertTrue(arc.first().z < -60_000.0, "it starts at the left, which is north")
        assertTrue(arc.last().z > -60_000.0)
        val label = RangeRings.label(truck, 200.0).let { map.fromLonLat(it.lon, it.lat)!! }
        assertEquals(200.0, hypot(label.x - 30_000.0, label.z + 60_000.0), 1e-3)
    }
}
