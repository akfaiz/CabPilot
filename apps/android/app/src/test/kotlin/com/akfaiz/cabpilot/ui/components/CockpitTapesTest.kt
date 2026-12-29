package com.akfaiz.cabpilot.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class CockpitTapesTest {
    @Test
    fun a_heading_is_never_360() {
        assertEquals(0, headingDegrees(359.7))
        assertEquals(0, headingDegrees(0.0))
        assertEquals(284, headingDegrees(284.4))
        assertEquals(350, headingDegrees(-10.0))
    }

    /** Past north the tape goes on the way the truck turns, and does not run back around. */
    @Test
    fun the_tape_turns_the_short_way() {
        assertEquals(370f, shortestTurn(350f, 10f), 0.001f)
        assertEquals(-10f, shortestTurn(10f, 350f), 0.001f)
        assertEquals(100f, shortestTurn(90f, 100f), 0.001f)
        assertEquals("after several turns too", 730f, shortestTurn(719f, 10f), 0.001f)
        assertEquals(45f, shortestTurn(45f, 45f), 0.001f)
    }
}
