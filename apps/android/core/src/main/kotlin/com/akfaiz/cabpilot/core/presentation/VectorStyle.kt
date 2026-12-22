package com.akfaiz.cabpilot.core.presentation

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Turns an APK style template into the style the map renderer loads (map-package, "What a client
 * must do" step 4: the map is drawn from APK assets only, nothing points at the network).
 *
 * The template is checked, not trusted: one vector source named [SOURCE] whose URL is still the
 * placeholder, no `sprite`, no `tiles` list, no layer that reads another source, and `glyphs` only if it
 * is exactly [GLYPHS], the font files inside the APK. The
 * placeholder is then replaced by the local package. A template edit that would add a network
 * resource fails here, in a unit test, instead of on a tablet.
 */
object VectorStyle {
    const val SOURCE = "map"
    const val PLACEHOLDER = "{{TILES_URL}}"

    /** Every style layer that draws secret roads has an id with this start; the setting shows or hides them by it. */
    const val SECRET_ROAD_LAYER_PREFIX = "secret-roads-"

    /** The layer of the traffic lights and nothing else; the setting shows or hides it. */
    const val TRAFFIC_LIGHT_LAYER = "traffic-lights"

    /** The lowest style layer of icons and names, all of which are over the roads and buildings: the route goes under it. */
    const val FIRST_ICON_LAYER = "pois"

    /** The one glyph location a style may name: font ranges bundled in the APK (OFL, `assets/glyphs`). */
    const val GLYPHS = "asset://glyphs/{fontstack}/{range}.pbf"

    private val safePath = Regex("/[A-Za-z0-9._/-]+\\.pmtiles")

    /** The renderer's URL for a package file. Only plain, absolute app-private paths are accepted. */
    fun sourceUrl(packagePath: String): String {
        require(safePath.matches(packagePath) && !packagePath.contains("..")) { "unsafe package path" }
        return "pmtiles://file://$packagePath"
    }

    fun build(template: String, packagePath: String): String {
        val url = sourceUrl(packagePath)
        val style = Json.parseToJsonElement(template).jsonObject
        require(style["version"]?.jsonPrimitive?.content == "8") { "style version is not 8" }
        require("sprite" !in style) { "the style must not name a sprite" }
        require(style["glyphs"]?.jsonPrimitive?.content.let { it == null || it == GLYPHS }) { "the glyphs must come from the APK" }
        val sources = style["sources"]?.jsonObject ?: error("the style has no sources")
        require(sources.keys == setOf(SOURCE)) { "the style must have exactly one source, $SOURCE" }
        val source = sources.getValue(SOURCE).jsonObject
        require(source["type"]?.jsonPrimitive?.content == "vector") { "the source is not a vector source" }
        require(source["url"]?.jsonPrimitive?.content == PLACEHOLDER) { "the source URL is not the placeholder" }
        require("tiles" !in source) { "the source must not list tile URLs" }
        for (layer in style["layers"]?.jsonArray ?: error("the style has no layers")) {
            val used = layer.jsonObject["source"]?.jsonPrimitive?.content
            require(used == null || used == SOURCE) { "a layer reads another source: $used" }
        }
        val local = JsonObject(source + ("url" to JsonPrimitive(url)))
        val result: JsonElement = JsonObject(style + ("sources" to JsonObject(mapOf(SOURCE to local))))
        return result.toString()
    }
}
