package com.akfaiz.cabpilot.ui.components

import org.junit.Assert.assertTrue
import org.junit.Test

class LeatherGrainTest {
    private val grain = leatherGrain()

    /** The shade of a pixel, darker below zero and lighter above. */
    private fun shade(x: Int, y: Int): Int {
        val pixel = grain[y * GRAIN_SIZE + x]
        return (pixel ushr 24) * if (pixel and 0xFFFFFF == 0) -1 else 1
    }

    @Test
    fun it_only_shades_the_panel_and_no_more_than_the_words_on_it_can_bear() {
        val shades = grain.indices.map { shade(it % GRAIN_SIZE, it / GRAIN_SIZE) }
        assertTrue(shades.min() in -CREASE_ALPHA..-CREASE_ALPHA / 2)
        assertTrue(shades.max() in 1..SHEEN_ALPHA)
    }

    @Test
    fun it_repeats_without_a_seam() {
        fun step(from: Int, to: Int) = (0 until GRAIN_SIZE).sumOf { kotlin.math.abs(shade(from, it) - shade(to, it)) + kotlin.math.abs(shade(it, from) - shade(it, to)) }
        // From the last pixels to the first ones is a step like any other.
        val within = (1 until GRAIN_SIZE).maxOf { step(it - 1, it) }
        assertTrue(step(GRAIN_SIZE - 1, 0) <= within)
    }
}
