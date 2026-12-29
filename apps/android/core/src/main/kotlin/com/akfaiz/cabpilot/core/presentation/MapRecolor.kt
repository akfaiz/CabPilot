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
 * paint that is in [colors] is exchanged, wherever an expression holds it. In the layers whose id [lines] matches,
 * [lineColors] come first, for roads that the template draws in the same colors as others.
 */
class MapRecolor(private val colors: Map<String, String>, private val lines: Regex, lineColors: Map<String, String>) {
    private val ofLines = colors + lineColors

    fun apply(style: String): String {
        val root = Json.parseToJsonElement(style).jsonObject
        val layers = root.getValue("layers").jsonArray.map { layer ->
            val fields = layer.jsonObject
            val paint = fields["paint"]?.jsonObject ?: return@map layer
            val by = if (lines.matches(fields.getValue("id").jsonPrimitive.content)) ofLines else colors
            JsonObject(fields + ("paint" to JsonObject(paint.mapValues { exchange(it.value, by) })))
        }
        return JsonObject(root + ("layers" to JsonArray(layers))).toString()
    }

    /** What a [color] of the template becomes; of a larger road's where [ofLine]. */
    fun of(color: String, ofLine: Boolean = false): String = (if (ofLine) ofLines else colors)[color] ?: color

    private fun exchange(value: JsonElement, by: Map<String, String>): JsonElement = when (value) {
        is JsonArray -> JsonArray(value.map { exchange(it, by) })
        is JsonObject -> JsonObject(value.mapValues { exchange(it.value, by) })
        is JsonPrimitive -> by[value.content.takeIf { value.isString }]?.let(::JsonPrimitive) ?: value
    }

    companion object {
        /** The dark style without its blue and green: charcoal land and gray roads on black, so the route is the only color. */
        val MODERN = MapRecolor(
            colors = mapOf(
                "#0a1621" to "#07090c",
                "#192d29" to "#14171b",
                "#10312e" to "#191d20",
                "#163e30" to "#1e2224",
                "#22472d" to "#222527",
                "#344e2c" to "#262929",
                "#48522c" to "#2a2c2b",
                "#574f2d" to "#302f2c",
                "#5e4a2e" to "#35322d",
                "#634832" to "#3a352f",
                "#6a5042" to "#403b36",
                "#77655c" to "#4a4541",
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
                "#243644" to "#23282d",
                "#4d6985" to "#4c5660",
                "#0d1c2a" to "#07090c",
                "#8db6d0" to "#a9b4be",
                "#7e9db5" to "#8b96a0",
                "#9fb8c4" to "#b2b7bc",
            ),
            lines = Regex("(elevated-)?(roads|fades|fades-ends)-(main|motorway)(-\\d+)?"),
            lineColors = mapOf("#3a5066" to "#525c66", "#243644" to "#31383f", "#4d6985" to "#6a7681"),
        )

        /** The dark style in neutral grays, a little lighter than the modern one, for an amber route. */
        val RETRO = MapRecolor(
            colors = mapOf(
                "#0a1621" to "#121111",
                "#192d29" to "#1e1d1c",
                "#10312e" to "#222120",
                "#163e30" to "#262524",
                "#22472d" to "#292827",
                "#344e2c" to "#2d2c2b",
                "#48522c" to "#302f2e",
                "#574f2d" to "#353332",
                "#5e4a2e" to "#393836",
                "#634832" to "#3e3c3a",
                "#6a5042" to "#444240",
                "#77655c" to "#4e4c4a",
                "#4d7088" to "#696764",
                "#14293c" to "#292827",
                "#0f2233" to "#232221",
                "#10302c" to "#252423",
                "#122638" to "#262524",
                "#1b3248" to "#333130",
                "#24425c" to "#3f3d3b",
                "#4f86a8" to "#797774",
                "#7790a5" to "#8f8d8a",
                "#5c768e" to "#686664",
                "#3a5066" to "#4b4947",
                "#243644" to "#2f2e2d",
                "#4d6985" to "#5f5d5a",
                "#e6edf3" to "#f0efed",
                "#0d1c2a" to "#121111",
                "#8db6d0" to "#c2c0bc",
                "#7e9db5" to "#9d9b98",
                "#9fb8c4" to "#bcb9b5",
            ),
            lines = Regex("(elevated-)?(roads|fades|fades-ends)-(main|motorway)(-\\d+)?"),
            lineColors = mapOf("#3a5066" to "#696764", "#243644" to "#403e3c", "#4d6985" to "#85827e"),
        )

        /** The light style as a printed road map: pale ground, white roads and yellow motorways, for a route as blue as the signs. */
        val SIGNS = MapRecolor(
            colors = mapOf(
                "#c9dfee" to "#a9cfe6",
                "#e9efe1" to "#eceee6",
                "#b0d9c6" to "#c3dbbb",
                "#c4e3c5" to "#d3e3c4",
                "#d3e8c1" to "#e0e8d4",
                "#e2ecbd" to "#e6ead9",
                "#ece8b8" to "#e9e8d6",
                "#e8d9ab" to "#e6e1cd",
                "#dac49b" to "#ddd6c0",
                "#c9ab8c" to "#d2c9b4",
                "#b99c88" to "#c6bdab",
                "#c9bab0" to "#d0cac0",
                "#7f9fb6" to "#7fa9c4",
                "#dbe6ee" to "#dddfd8",
                "#cddce7" to "#d2d5cd",
                "#d2e6dd" to "#cfe0bd",
                "#e0eaf1" to "#e1e3dc",
                "#d3dfe8" to "#d2d4cd",
                "#c3d2de" to "#c6c9c1",
                "#6f9ab5" to "#7d99ad",
                "#7f97a8" to "#8d938e",
                "#90a2ae" to "#a7ada9",
                "#c8d5db" to "#d3d6d1",
            ),
            lines = Regex("(elevated-)?(roads|fades|fades-ends)-motorway(-\\d+)?"),
            lineColors = mapOf("#ffffff" to "#ffd84d", "#c8d5db" to "#dcb93c"),
        )

        /** The dark style as lines on black glass: the roads are dark between two teal edges, the larger ones brighter, for an amber route. */
        val VFD = MapRecolor(
            colors = mapOf(
                "#0a1621" to "#07191c",
                "#192d29" to "#030606",
                "#10312e" to "#040a0a",
                "#163e30" to "#050d0d",
                "#22472d" to "#061010",
                "#344e2c" to "#071313",
                "#48522c" to "#081616",
                "#574f2d" to "#091919",
                "#5e4a2e" to "#0a1c1c",
                "#634832" to "#0b1f1f",
                "#6a5042" to "#0d2323",
                "#77655c" to "#102828",
                "#4d7088" to "#1c5054",
                "#14293c" to "#071312",
                "#0f2233" to "#050e0e",
                "#10302c" to "#06110e",
                "#122638" to "#071211",
                "#1b3248" to "#0d2a28",
                "#24425c" to "#174540",
                "#4f86a8" to "#3b8f86",
                "#7790a5" to "#2f8078",
                "#5c768e" to "#256860",
                "#3a5066" to "#051010",
                "#243644" to "#030909",
                "#4d6985" to "#0a1d1c",
                "#e6edf3" to "#c3ccce",
                "#0d1c2a" to "#030606",
                "#8db6d0" to "#6fcfc0",
                "#7e9db5" to "#5f8f8a",
                "#9fb8c4" to "#4f8f88",
            ),
            lines = Regex("(elevated-)?casing-(main|motorway)(-\\d+)?"),
            lineColors = mapOf("#5c768e" to "#3a9c92"),
        )

        /** The dark style as the navigation display of an airliner: near black, with gray roads and dark blue water, for a magenta route. */
        val COCKPIT = MapRecolor(
            colors = mapOf(
                "#0a1621" to "#0c2534",
                "#192d29" to "#0a0f12",
                "#10312e" to "#0d1316",
                "#163e30" to "#101719",
                "#22472d" to "#12191b",
                "#344e2c" to "#141c1d",
                "#48522c" to "#171f1f",
                "#574f2d" to "#1a2222",
                "#5e4a2e" to "#1d2524",
                "#634832" to "#212827",
                "#6a5042" to "#262d2c",
                "#77655c" to "#2e3535",
                "#4d7088" to "#1f4a60",
                "#14293c" to "#12181d",
                "#0f2233" to "#0e1317",
                "#10302c" to "#0d1a16",
                "#122638" to "#10161a",
                "#1b3248" to "#19222a",
                "#24425c" to "#232e38",
                "#4f86a8" to "#3f7f9a",
                "#7790a5" to "#6b7a87",
                "#5c768e" to "#05080a",
                "#3a5066" to "#36424c",
                "#243644" to "#1c2329",
                "#4d6985" to "#46545f",
                "#0d1c2a" to "#05080a",
                "#8db6d0" to "#a3b2be",
                "#7e9db5" to "#8d99a5",
                "#9fb8c4" to "#5b6a75",
            ),
            lines = Regex("(elevated-)?(roads|fades|fades-ends)-(main|motorway)(-\\d+)?"),
            lineColors = mapOf("#3a5066" to "#5d6c78", "#243644" to "#2e3740", "#4d6985" to "#75858f"),
        )
    }
}
