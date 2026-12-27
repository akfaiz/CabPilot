package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.core.presentation.CueNotices

class CueNoticesTest {
    private val notices = CueNotices()

    private fun said(vararg held: Long): List<Long> = notices.see(held.map { Cue(it, Turn.LEFT) }).map { it.sequence }

    @Test
    fun each_announcement_is_said_once_for_as_long_as_it_holds() {
        assertEquals(emptyList(), said())
        assertEquals(listOf(1L), said(1))
        assertEquals(emptyList(), said(1))
        assertEquals(emptyList(), said())
        assertEquals(emptyList(), said(1))
    }

    @Test
    fun two_that_come_together_are_both_said_the_older_first() {
        said()
        assertEquals(listOf(1L, 2L), said(2, 1))
    }

    @Test
    fun what_holds_already_at_the_first_look_is_not_said_late() {
        assertEquals(emptyList(), said(4, 5))
        assertEquals(listOf(6L), said(5, 6))
    }
}
