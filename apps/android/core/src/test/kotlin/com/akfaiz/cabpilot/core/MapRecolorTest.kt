package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.presentation.MapRecolor
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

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

    /** A color of the ground that is new in the dark style and not here would show as green land on the gray dashboards. */
    @Test
    fun theDashboardsExchangeEveryColorOfTheGround() {
        val color = Regex("#[0-9a-f]{6}")
        fun ground(style: String) = Json.parseToJsonElement(style).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            .filter { it.getValue("id").jsonPrimitive.content in setOf("background", "land", "contours", "water") }
            .flatMap { layer -> color.findAll(layer.getValue("paint").toString()).map { it.value } }
        val dark = File("../app/src/main/assets/styles/dark.json").readText()
        val before = ground(dark)
        assertTrue(before.size > 10, "$before")
        for (recolor in listOf(MapRecolor.MODERN, MapRecolor.RETRO)) {
            assertEquals(emptySet(), ground(recolor.apply(dark)).toSet() intersect before.toSet())
        }
    }
}
