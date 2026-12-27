package com.akfaiz.cabpilot.ui.speech

import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.LaneChoice
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.domain.Then
import com.akfaiz.cabpilot.core.domain.Turn
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Locale

/** Which phrase of `strings.xml` an announcement uses, with which arguments. The phrases themselves are translated. */
class SpokenWordsTest {
    /** A stand-in for the resources: the phrase and its arguments, so the test sees which one was asked for. */
    private fun words(cue: Cue) = spokenWords(
        cue,
        string = { id, args -> "$id$args" },
        inMeters = { meters, what -> "${R.plurals.speak_in_meters}[$meters, $what]" },
    )

    private fun said(turn: Turn, exit: Int = 0, inMeters: Int? = null) = Cue(1, turn, exit, inMeters)

    @Test
    fun a_turn_is_its_phrase_and_a_distance_goes_in_front() {
        assertEquals("${R.string.speak_left}[]", words(said(Turn.LEFT)))
        assertEquals(
            "${R.plurals.speak_in_meters}[300, ${R.string.speak_right}[]]",
            words(said(Turn.RIGHT, inMeters = 300)),
        )
    }

    @Test
    fun the_lanes_go_after_the_turn_so_the_distance_is_that_of_the_turn() {
        val twoRight = said(Turn.RIGHT, inMeters = 300).copy(lanes = LaneChoice(LaneChoice.Side.RIGHT, 2))
        val both = "${R.string.speak_with_lanes}[${R.string.speak_right}[], ${R.string.lanes_right}[2]]"
        assertEquals("${R.plurals.speak_in_meters}[300, $both]", words(twoRight))
        assertEquals(both, words(twoRight.copy(inMeters = null)))
    }

    @Test
    fun what_comes_right_after_a_turn_goes_before_the_lanes() {
        val spoken = said(Turn.RIGHT, inMeters = 300).copy(then = Then(Turn.ROUNDABOUT, exit = 2))
        val both = "${R.string.speak_then}[${R.string.speak_right}[], ${R.string.speak_roundabout_exit_2}[]]"
        assertEquals("${R.plurals.speak_in_meters}[300, $both]", words(spoken))
        val lanes = "${R.string.speak_with_lanes}[$both, ${R.string.lanes_right}[2]]"
        assertEquals("${R.plurals.speak_in_meters}[300, $lanes]", words(spoken.copy(lanes = LaneChoice(LaneChoice.Side.RIGHT, 2))))
    }

    @Test
    fun every_choice_of_lanes_has_its_own_phrase() {
        val all = (LaneChoice.Side.entries - LaneChoice.Side.UNKNOWN).flatMap { side -> listOf(1, 2, 3).map { words(said(Turn.LEFT).copy(lanes = LaneChoice(side, it))) } }
        assertEquals("$all", all.size, all.toSet().size)
    }

    @Test
    fun lanes_at_a_side_that_is_not_known_are_not_named() {
        val turn = said(Turn.RIGHT, inMeters = 300)
        assertEquals(words(turn), words(turn.copy(lanes = LaneChoice(LaneChoice.Side.UNKNOWN, 2))))
    }

    @Test
    fun every_turn_has_its_own_phrase() {
        val all = Turn.entries.map { words(said(it)) }
        assertEquals("no two turns share a phrase: $all", all.size, all.toSet().size)
    }

    @Test
    fun the_arrival_has_one_phrase_with_a_distance_and_one_without() {
        assertEquals("${R.plurals.speak_in_meters}[300, ${R.string.speak_arrive}[]]", words(said(Turn.ARRIVE, inMeters = 300)))
        assertEquals("${R.string.speak_arriving}[]", words(said(Turn.ARRIVE)))
    }

    @Test
    fun a_language_without_phrases_of_its_own_is_spoken_in_english() {
        assertEquals(Locale.ENGLISH, spokenLanguage(Locale.FRANCE))
        assertEquals("a voice of the country is kept", Locale.UK, spokenLanguage(Locale.UK))
        listOf("id-ID", "in-ID", "de-DE", "pt-BR", "pt-PT").map(Locale::forLanguageTag).forEach { assertEquals(it, spokenLanguage(it)) }
    }

    @Test
    fun the_word_to_leave_a_roundabout_is_said_alone() {
        assertEquals("${R.string.speak_leave_now}[]", words(said(Turn.ROUNDABOUT, exit = 2).copy(leaveNow = true)))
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
