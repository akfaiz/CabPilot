package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.MapType
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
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
 * placeholder, at most one more, [HEIGHTS] with the heights of the ground, no `sprite`, no `tiles` list, no
 * layer that reads another source, and `glyphs` only if it
 * is exactly [GLYPHS], the font files inside the APK. The
 * placeholders are then replaced by the local files; without heights their source and its layers are left out. A template edit that would add a network
 * resource fails here, in a unit test, instead of on a tablet.
 */
object VectorStyle {
    const val SOURCE = "map"
    const val PLACEHOLDER = "{{TILES_URL}}"

    /** The source with the heights of the ground, for the shading of slopes. */
    const val HEIGHTS = "heights"
    const val HEIGHTS_PLACEHOLDER = "{{HEIGHTS_URL}}"

    /** Every style layer that draws secret roads has an id with this start; the setting shows or hides them by it. */
    const val SECRET_ROAD_LAYER_PREFIX = "secret-roads-"

    /** The layer of the traffic lights and nothing else; the setting shows or hides it. */
    const val TRAFFIC_LIGHT_LAYER = "traffic-lights"

    /** The layer of the speed cameras and nothing else; the setting shows or hides it. */
    const val SPEED_CAMERA_LAYER = "speed-cameras"

    /** The layer that shades the slopes, in a style with heights. */
    const val HILLSHADE_LAYER = "hillshade"

    /** The layers of the ground that not every type of the map shows, and whether [type] does. */
    fun groundLayers(type: MapType): Map<String, Boolean> {
        val plain = type == MapType.PLAIN
        return mapOf("land-plain" to plain, "land" to !plain, "contours" to !plain, HILLSHADE_LAYER to (type == MapType.TERRAIN))
    }

    /** The lowest style layer of icons and names, all of which are over the roads and buildings: the route goes under it. */
    const val FIRST_ICON_LAYER = "pois"

    /** The font of the names on the map, the only one the app has glyphs of. */
    const val FONT = "NotoSans-Bold"

    /** The one glyph location a style may name: font ranges bundled in the APK (OFL, `assets/glyphs`). */
    const val GLYPHS = "asset://glyphs/{fontstack}/{range}.pbf"

    private val safePath = Regex("/[A-Za-z0-9._/-]+\\.pmtiles")

    /** The renderer's URL for a package file. Only plain, absolute app-private paths are accepted. */
    fun sourceUrl(packagePath: String): String {
        require(safePath.matches(packagePath) && !packagePath.contains("..")) { "unsafe package path" }
        return "pmtiles://file://$packagePath"
    }

    fun build(template: String, packagePath: String, heightsPath: String? = null): String {
        val url = sourceUrl(packagePath)
        val style = Json.parseToJsonElement(template).jsonObject
        require(style["version"]?.jsonPrimitive?.content == "8") { "style version is not 8" }
        require("sprite" !in style) { "the style must not name a sprite" }
        require(style["glyphs"]?.jsonPrimitive?.content.let { it == null || it == GLYPHS }) { "the glyphs must come from the APK" }
        val sources = style["sources"]?.jsonObject ?: error("the style has no sources")
        require(SOURCE in sources && (sources.keys - SOURCE - HEIGHTS).isEmpty()) { "the style must have the source $SOURCE and no other but $HEIGHTS" }
        val local = buildMap {
            put(SOURCE, localSource(sources.getValue(SOURCE).jsonObject, "vector", PLACEHOLDER, url))
            sources[HEIGHTS]?.let { source ->
                // Checked also when it is left out.
                val heights = localSource(source.jsonObject, "raster-dem", HEIGHTS_PLACEHOLDER, heightsPath?.let(::sourceUrl) ?: "")
                if (heightsPath != null) put(HEIGHTS, heights)
            }
        }
        val layers = (style["layers"]?.jsonArray ?: error("the style has no layers")).filter { layer ->
            val used = layer.jsonObject["source"]?.jsonPrimitive?.content
            require(used == null || used in sources) { "a layer reads another source: $used" }
            used == null || used in local
        }
        val result: JsonElement = JsonObject(style + ("sources" to JsonObject(local)) + ("layers" to JsonArray(layers)))
        return result.toString()
    }

    /** [source] with the local [url], if it is of the [type] and has nothing but the [placeholder] to load from. */
    private fun localSource(source: JsonObject, type: String, placeholder: String, url: String): JsonObject {
        require(source["type"]?.jsonPrimitive?.content == type) { "the source is not a $type source" }
        require(source["url"]?.jsonPrimitive?.content == placeholder) { "the source URL is not the placeholder" }
        require("tiles" !in source) { "the source must not list tile URLs" }
        return JsonObject(source + ("url" to JsonPrimitive(url)))
    }
}
