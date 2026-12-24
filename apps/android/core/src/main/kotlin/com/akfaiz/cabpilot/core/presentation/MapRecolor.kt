package com.akfaiz.cabpilot.core.presentation

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * The same style in other colors, so that one more look of the map is no further style file. Each color in a layer's
 * paint that is in [colors] is exchanged, wherever an expression holds it. The layers whose id [lines] matches take
 * [lineColor] for their line, for roads that the template draws in the same color as others.
 */
class MapRecolor(private val colors: Map<String, String>, private val lines: Regex, private val lineColor: String) {
    fun apply(style: String): String {
        val root = Json.parseToJsonElement(style).jsonObject
        val layers = root.getValue("layers").jsonArray.map { layer ->
            val fields = layer.jsonObject
            val paint = fields["paint"]?.jsonObject ?: return@map layer
            var recolored = JsonObject(paint.mapValues { exchange(it.value) })
            if (lines.matches(fields.getValue("id").jsonPrimitive.content)) recolored = JsonObject(recolored + ("line-color" to JsonPrimitive(lineColor)))
            JsonObject(fields + ("paint" to recolored))
        }
        return JsonObject(root + ("layers" to JsonArray(layers))).toString()
    }

    private fun exchange(value: JsonElement): JsonElement = when (value) {
        is JsonArray -> JsonArray(value.map(::exchange))
        is JsonObject -> JsonObject(value.mapValues { exchange(it.value) })
        is JsonPrimitive -> colors[value.content.takeIf { value.isString }]?.let(::JsonPrimitive) ?: value
    }

    companion object {
        /** The light style as a printed road map of old: paper land, amber main roads. The roads are nearly as light as the land, so their edges are dark. */
        val RETRO = MapRecolor(
            colors = mapOf(
                "#c9dfee" to "#a9c6c4",
                "#e9efe1" to "#ebe0c2",
                "#ffffff" to "#fff9e8",
                "#90a2ae" to "#7a6430",
                "#707e88" to "#6b5526",
                "#7f97a8" to "#b08f4a",
                "#7f9fb6" to "#7fa5a3",
                "#b9dcc4" to "#c2cb9c",
                "#c6e3c3" to "#cbd0a2",
                "#dbebbf" to "#d8d7a8",
                "#eeeec0" to "#e6dba8",
                "#e6dcb4" to "#dfcf9e",
                "#dccbab" to "#d3bc8e",
                "#cfb79a" to "#c4a67c",
                "#dbe6ee" to "#e4d7b4",
                "#cddce7" to "#dccda6",
                "#d2e6dd" to "#d6d6ac",
                "#e0eaf1" to "#e6dabb",
                "#d3dfe8" to "#d9cba6",
                "#c3d2de" to "#cfbf98",
                "#6f9ab5" to "#9c7f3c",
                "#3f6784" to "#6b4f1e",
                "#4d6a80" to "#5c4a2c",
                "#1b2a37" to "#33291a",
                "#e8edf0" to "#f6efd9",
            ),
            lines = Regex("(elevated-)?roads-(main|motorway)(-\\d+)?"),
            lineColor = "#f0c565",
        )

        /** The dark style without its blue and green: charcoal land and gray roads on black, so the route is the only color. */
        val MODERN = MapRecolor(
            colors = mapOf(
                "#0a1621" to "#07090c",
                "#192d29" to "#14171b",
                "#12332e" to "#191d20",
                "#17402f" to "#1e2224",
                "#2c4a2a" to "#242728",
                "#4a512a" to "#2a2c2b",
                "#5a4d2a" to "#302f2c",
                "#5c4429" to "#35322d",
                "#5a3d26" to "#3a352f",
                "#4d7088" to "#4a5661",
                "#14293c" to "#1f242a",
                "#0f2233" to "#1a1e23",
                "#10302c" to "#1b211f",
                "#122638" to "#1c2126",
                "#1b3248" to "#272d34",
                "#24425c" to "#323a43",
                "#4f86a8" to "#66727d",
                "#7790a5" to "#7d8791",
                "#5c768e" to "#59636d",
                "#3a5066" to "#3b434b",
                "#8094a7" to "#7f8a94",
                "#0d1c2a" to "#07090c",
                "#8db6d0" to "#a9b4be",
                "#7e9db5" to "#8b96a0",
            ),
            lines = Regex("(elevated-)?roads-(main|motorway)(-\\d+)?"),
            lineColor = "#525c66",
        )
    }
}
