package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.presentation.MapRecolor
import kotlin.test.Test
import kotlin.test.assertEquals

class MapRecolorTest {
    private val recolor = MapRecolor(mapOf("#ffffff" to "#000000"), Regex("roads-main"), "#ff0000")

    @Test
    fun exchangesTheColorsOfThePaintAndGivesThePickedRoadsTheirOwn() {
        val style = """{"layers":[{"id":"roads-local","paint":{"line-color":["step",["zoom"],"#ffffff",8,"#123456"],"line-width":2}},{"id":"roads-main","paint":{"line-color":"#ffffff"}},{"id":"places","layout":{"text-field":"#ffffff"}}]}"""
        assertEquals(
            """{"layers":[{"id":"roads-local","paint":{"line-color":["step",["zoom"],"#000000",8,"#123456"],"line-width":2}},{"id":"roads-main","paint":{"line-color":"#ff0000"}},{"id":"places","layout":{"text-field":"#ffffff"}}]}""",
            recolor.apply(style),
        )
    }
}
