package com.akfaiz.cabpilot.ui.settings

import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import com.akfaiz.cabpilot.core.domain.BoxButton.BEACON
import com.akfaiz.cabpilot.core.domain.BoxButton.HORN
import com.akfaiz.cabpilot.core.domain.BoxButton.LIGHTS
import com.akfaiz.cabpilot.core.domain.BoxButton.WIPERS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ButtonGridTest {
    /** Two across and three buttons, the second row higher than the first. */
    private val cells = listOf(IntRect(0, 0, 100, 80), IntRect(110, 0, 210, 80), IntRect(0, 90, 100, 200))

    @Test
    fun `a button takes the cell its middle is in`() {
        assertEquals(0, cellAt(cells, IntOffset(50, 40)))
        assertEquals(1, cellAt(cells, IntOffset(110, 0)))
        assertEquals(2, cellAt(cells, IntOffset(99, 199)))
    }

    @Test
    fun `between two cells it stays where it was`() {
        assertNull(cellAt(cells, IntOffset(105, 40)))
        assertNull(cellAt(cells, IntOffset(50, 85)))
        assertNull(cellAt(emptyList(), IntOffset.Zero))
    }

    @Test
    fun `the free room after the last button is the last place`() {
        assertEquals(2, cellAt(cells, IntOffset(160, 150)))
        // Beside the first row there is none.
        assertNull(cellAt(cells, IntOffset(230, 40)))
    }

    @Test
    fun `the others make room for a moved button`() {
        val shown = listOf(LIGHTS, BEACON, WIPERS, HORN)
        assertEquals(listOf(BEACON, WIPERS, LIGHTS, HORN), shown.moved(0, 2))
        assertEquals(listOf(HORN, LIGHTS, BEACON, WIPERS), shown.moved(3, 0))
    }
}
