package com.akfaiz.cabpilot.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class LcdReadingsTest {
    @Test
    fun every_digit_lights_its_own_segments() {
        assertEquals(10, ('0'..'9').map(::litSegments).toSet().size)
        assertEquals("abcdefg", litSegments('8'))
        assertEquals("bc", litSegments('1'))
        assertEquals("a value that is not known is a dash", "g", litSegments('–'))
        assertEquals("", litSegments(' '))
    }

    /** The VFD dashboard shows the gear in segments: each letter it can start with has a shape of its own, unlike any digit's. */
    @Test
    fun the_letters_of_a_gear_are_told_from_the_digits() {
        val letters = "DNR".map(::litSegments)
        assertEquals(3, letters.toSet().size)
        assertEquals(emptySet<String>(), letters.toSet() intersect ('0'..'9').map(::litSegments).toSet())
        assertEquals("bcdeg", litSegments('D'))
    }

    /** The words of each language stay words, whatever stands between the numbers. */
    @Test
    fun the_numbers_in_words_are_told_apart() {
        assertEquals(listOf("10", "h ", "04", "m"), segmentRuns("10h 04m"))
        assertEquals(listOf("1", ".", "240", " km"), segmentRuns("1.240 km"))
        assertEquals(listOf("31", "%"), segmentRuns("31%"))
        assertEquals(listOf("Now"), segmentRuns("Now"))
        assertEquals(emptyList<String>(), segmentRuns(""))
    }
}
