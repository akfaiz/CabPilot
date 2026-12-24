package com.akfaiz.cabpilot.ui.map

import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.guidance.LaneChoice
import com.akfaiz.cabpilot.core.domain.guidance.Spoken
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import org.junit.Assert.assertEquals
import org.junit.Test

/** Which phrase of `strings.xml` an announcement uses, with which arguments. The phrases themselves are translated. */
class SpokenWordsTest {
    /** A stand-in for the resources: the phrase and its arguments, so the test sees which one was asked for. */
    private fun words(spoken: Spoken) = spokenWords(
        spoken,
        string = { id, args -> "$id$args" },
        inMeters = { meters, what -> "${R.plurals.speak_in_meters}[$meters, $what]" },
    )

    private fun said(turn: Turn?, exit: Int = 0, inMeters: Int? = null) = Spoken("key", turn, exit, inMeters)

    @Test
    fun a_turn_is_its_phrase_and_a_distance_goes_in_front() {
        assertEquals("${R.string.speak_left}[]", words(said(Turn.LEFT)))
        assertEquals(
            "${R.plurals.speak_in_meters}[300, ${R.string.speak_right}[]]",
            words(said(Turn.RIGHT, inMeters = 300)),
        )
    }

    @Test
    fun the_lanes_go_before_the_turn_and_after_the_distance() {
        val twoRight = said(Turn.RIGHT, inMeters = 300).copy(lanes = LaneChoice(LaneChoice.Side.RIGHT, 2))
        val then = "${R.string.speak_lanes_then}[${R.string.lanes_right}[2], ${R.string.speak_right}[]]"
        assertEquals("${R.plurals.speak_in_meters}[300, $then]", words(twoRight))
        assertEquals(then, words(twoRight.copy(inMeters = null)))
    }

    @Test
    fun every_choice_of_lanes_has_its_own_phrase() {
        val all = LaneChoice.Side.entries.flatMap { side -> listOf(1, 2, 3).map { words(said(Turn.LEFT).copy(lanes = LaneChoice(side, it))) } }
        assertEquals("$all", all.size, all.toSet().size)
    }

    @Test
    fun every_turn_has_its_own_phrase() {
        val all = (Turn.entries.map { it } + listOf(null)).map { words(said(it)) }
        assertEquals("no two turns share a phrase: $all", all.size, all.toSet().size)
    }

    @Test
    fun the_arrival_is_a_phrase_of_its_own() {
        assertEquals("${R.string.speak_arrive}[]", words(said(null)))
    }

    @Test
    fun a_roundabout_names_its_exit_by_a_whole_phrase() {
        assertEquals("${R.string.speak_roundabout_exit_1}[]", words(said(Turn.ROUNDABOUT, 1)))
        assertEquals("${R.string.speak_roundabout_exit_2}[]", words(said(Turn.ROUNDABOUT, 2)))
        assertEquals("${R.string.speak_roundabout_exit_3}[]", words(said(Turn.ROUNDABOUT, 3)))
        assertEquals("${R.string.speak_roundabout_exit_4}[]", words(said(Turn.ROUNDABOUT, 4)))
        assertEquals("${R.string.speak_roundabout_exit_5}[]", words(said(Turn.ROUNDABOUT, 5)))
    }

    @Test
    fun a_later_exit_is_a_number_and_an_unknown_exit_is_just_the_roundabout() {
        assertEquals("${R.string.speak_roundabout_exit_n}[6]", words(said(Turn.ROUNDABOUT, 6)))
        assertEquals("${R.string.speak_roundabout}[]", words(said(Turn.ROUNDABOUT, 0)))
    }
}
