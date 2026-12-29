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
    private val recolor = MapRecolor(mapOf("#ffffff" to "#000000"), Regex("roads-main"), mapOf("#ffffff" to "#ff0000"))

    @Test
    fun exchangesTheColorsOfThePaintAndGivesThePickedRoadsTheirOwn() {
        val style = """{"layers":[{"id":"roads-local","paint":{"line-color":["step",["zoom"],"#ffffff",8,"#123456"],"line-width":2}},{"id":"roads-main","paint":{"line-color":"#ffffff"}},{"id":"places","layout":{"text-field":"#ffffff"}}]}"""
        assertEquals(
            """{"layers":[{"id":"roads-local","paint":{"line-color":["step",["zoom"],"#000000",8,"#123456"],"line-width":2}},{"id":"roads-main","paint":{"line-color":"#ff0000"}},{"id":"places","layout":{"text-field":"#ffffff"}}]}""",
            recolor.apply(style),
        )
    }

    /** The roads near a crossing go from the color of their road to a darker and a lighter one: all three have to be of the dashboard. */
    @Test
    fun theDashboardsExchangeEveryColorOfTheRoads() {
        val color = Regex("#[0-9a-f]{6}")
        val road = Regex("(elevated-)?(roads|fades|casing)-.*")
        fun roads(style: String) = Json.parseToJsonElement(style).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            .filter { road.matches(it.getValue("id").jsonPrimitive.content) }
            .associate { layer -> layer.getValue("id").jsonPrimitive.content to color.findAll(layer.getValue("paint").toString()).map { it.value }.toList() }
        val dark = File("../app/src/main/assets/styles/dark.json").readText()
        val before = roads(dark).values.flatten().toSet()
        for (recolor in listOf(MapRecolor.MODERN, MapRecolor.RETRO, MapRecolor.VFD, MapRecolor.COCKPIT)) {
            val after = roads(recolor.apply(dark))
            assertEquals(emptySet(), after.values.flatten().toSet() intersect before)
            for (kind in listOf("local", "motorway")) assertEquals(after.getValue("roads-$kind").single(), after.getValue("fades-$kind")[1], kind)
        }
    }

    /** A color of the ground that is new in the dark style and not here would show as green land on the gray dashboards. */
    @Test
    fun theDashboardsExchangeEveryColorOfTheGround() {
        val color = Regex("#[0-9a-f]{6}")
        fun ground(style: String) = Json.parseToJsonElement(style).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            .filter { it.getValue("id").jsonPrimitive.content in setOf("background", "land-plain", "land", "contours", "water") }
            .flatMap { layer -> color.findAll(layer.getValue("paint").toString()).map { it.value } }
        val dark = File("../app/src/main/assets/styles/dark.json").readText()
        val before = ground(dark)
        assertTrue(before.size > 10, "$before")
        for (recolor in listOf(MapRecolor.MODERN, MapRecolor.RETRO, MapRecolor.VFD, MapRecolor.COCKPIT)) {
            assertEquals(emptySet(), ground(recolor.apply(dark)).toSet() intersect before.toSet())
        }
    }

    /** The road signs are light: they exchange the light style's colors, all of them there, and draw only the motorways yellow. */
    @Test
    fun theRoadSignsExchangeTheLightStyleAndDrawTheMotorwaysYellow() {
        val color = Regex("#[0-9a-f]{6}")
        val light = File("../app/src/main/assets/styles/light.json").readText()
        fun layers(style: String) = Json.parseToJsonElement(style).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            .associate { layer -> layer.getValue("id").jsonPrimitive.content to color.findAll(layer["paint"].toString()).map { it.value }.toList() }
        val before = layers(light)
        val after = layers(MapRecolor.SIGNS.apply(light))
        for (ground in listOf("background", "land-plain", "land", "contours", "water")) {
            assertEquals(emptySet(), after.getValue(ground).toSet() intersect before.getValue(ground).toSet(), ground)
        }
        for (road in listOf("roads-local", "roads-main")) assertEquals(listOf("#ffffff"), after.getValue(road), road)
        for (road in listOf("roads-motorway", "elevated-roads-motorway-1")) assertEquals(listOf("#ffd84d"), after.getValue(road), road)
        // No gray of a white road is left where a yellow one goes under another.
        for (kind in listOf("local", "motorway")) assertEquals(after.getValue("roads-$kind").single(), after.getValue("fades-$kind")[1], kind)
        assertEquals("#dcb93c", after.getValue("fades-motorway")[0])
    }

    /** On black glass a road is seen by its edges alone: they are lighter than what lies between them, and those of the larger roads the most. */
    @Test
    fun theVfdDrawsTheRoadsAsTwoEdges() {
        val dark = File("../app/src/main/assets/styles/dark.json").readText()
        val layers = Json.parseToJsonElement(MapRecolor.VFD.apply(dark)).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            .associateBy { it.getValue("id").jsonPrimitive.content }
        fun color(layer: String) = layers.getValue(layer).getValue("paint").jsonObject.getValue("line-color").jsonPrimitive.content
        for (kind in listOf("local", "junction", "main", "motorway")) assertEquals("#051010", color("roads-$kind"), kind)
        for (kind in listOf("local", "junction")) assertEquals("#256860", color("casing-$kind"), kind)
        for (edge in listOf("casing-main", "casing-motorway", "elevated-casing-motorway-1")) assertEquals("#3a9c92", color(edge), edge)
    }
}
