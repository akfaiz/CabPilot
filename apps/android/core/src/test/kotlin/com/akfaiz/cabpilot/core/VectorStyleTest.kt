package com.akfaiz.cabpilot.core

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.presentation.VectorStyle

class VectorStyleTest {
    private val path = "/data/user/0/com.akfaiz.cabpilot/files/maps/" + "ab12".repeat(16) + ".pmtiles"
    private val styles = File("../app/src/main/assets/styles")

    private fun template(name: String) = File(styles, "$name.json").also { assertTrue(it.isFile, "$it") }.readText()

    /** The shipped styles are the ones the app loads; they must pass the same checks as any template. */
    @Test
    fun the_shipped_styles_build_into_a_local_only_style() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val source = built.getValue("sources").jsonObject.getValue("map").jsonObject
            assertEquals("pmtiles://file://$path", source.getValue("url").jsonPrimitive.content)
            assertEquals("vector", source.getValue("type").jsonPrimitive.content)
            assertFalse(VectorStyle.PLACEHOLDER in built.toString())
            assertFalse("sprite" in built)
            assertEquals(VectorStyle.GLYPHS, built.getValue("glyphs").jsonPrimitive.content)
            assertTrue(File("../app/src/main/assets/glyphs/NotoSans-Bold/0-255.pbf").isFile, "the glyph files the style names are in the APK")
            assertFalse(Regex("https?:").containsMatchIn(built.toString()), "$name mentions a network URL")
            val layers = built.getValue("layers").jsonArray.map { it.jsonObject }
            val ids = layers.map { it.getValue("id").jsonPrimitive.content }
            assertEquals("background", ids.first())
            // From zoom 10 the land is drawn flat, in a color other than the sea (the background). The plain map has it so at every zoom.
            assertEquals(listOf("land-plain", "land"), ids.subList(1, 3), "$ids")
            val plain = layers[1]
            val land = layers[2]
            assertTrue("minzoom" !in plain && "maxzoom" !in plain, "$name ends the plain land at a zoom")
            assertEquals(land.getValue("source-layer"), plain.getValue("source-layer"))
            assertEquals(land.getValue("paint").jsonObject["fill-color"], plain.getValue("paint").jsonObject["fill-color"])
            // The ground colored by height lies over it at every zoom, under the water and the areas.
            assertEquals("contours", ids[3], "$ids")
            assertTrue("maxzoom" !in layers[3], "$name ends the heights at a zoom")
            assertEquals("contours", land.getValue("source-layer").jsonPrimitive.content)
            assertEquals(10, land.getValue("minzoom").jsonPrimitive.content.toInt())
            val seaColor = layers.first().getValue("paint").jsonObject.getValue("background-color").jsonPrimitive.content
            val landColor = land.getValue("paint").jsonObject.getValue("fill-color").jsonPrimitive.content
            assertTrue(seaColor != landColor, "$name draws the land in the color of the sea")
            // Water on the land has the color of the sea, so that a river mouth has no edge in it.
            assertEquals("water", ids[4], "$ids")
            assertEquals(seaColor, layers[4].getValue("paint").jsonObject.getValue("fill-color").jsonPrimitive.content)
            // The coast line lies right over the land and its water, and under everything else.
            assertEquals("coast", ids[5], "$ids")
            // Borders are over the ground and under the areas and the roads that pass them.
            assertEquals(listOf("borders-states", "borders-countries"), ids.subList(6, 8), "$ids")
            // Areas are drawn under every road.
            assertTrue(ids.indexOfLast { it.startsWith("prefabs-") } < ids.indexOfFirst { it.startsWith("roads-") }, "$ids")
            assertEquals(setOf("contours", "water", "coast", "borders", "roads", "fades", "prefabs", "buildings", "routes", "pois", "logos", "places"), layers.mapNotNull { it["source-layer"]?.jsonPrimitive?.content }.toSet())
            // Building footprints lie under the roads; the 3D walls stand over them and under the icons.
            assertTrue(ids.indexOf("buildings-footprint") < ids.indexOfFirst { it.startsWith("roads-") }, "$ids")
            assertTrue(ids.indexOf("buildings-3d") in (ids.indexOfLast { it.startsWith("roads-") } + 1) until ids.indexOf("pois"), "$ids")
            // Ferry and train lines are under the roads; their names are over the roads and under the city names.
            assertTrue(ids.indexOf("routes") < ids.indexOfFirst { it.startsWith("roads-") }, "$ids")
            assertTrue(ids.indexOf("routes-names") in (ids.indexOfLast { it.startsWith("roads-") } + 1) until ids.indexOf("places"), "$ids")
            // Country names (places of rank 0) have their own layer. It is the last one, since the renderer finds room for the names of
            // the top layer first: under the city names, hardly a country in Europe had room.
            assertEquals(listOf("places", "countries"), ids.takeLast(2), "$ids")
            // Road casings lie under every road fill; secret roads (dashed) lie over the normal ones and under the 3D walls.
            for (name2 in listOf("local", "junction", "main", "motorway")) {
                assertTrue(ids.indexOf("casing-$name2") < ids.indexOfFirst { it.startsWith("roads-") }, "casing-$name2")
                assertTrue(ids.indexOf("secret-roads-$name2") in (ids.indexOf("roads-motorway") + 1) until ids.indexOf("buildings-3d"), "secret-roads-$name2")
            }
            // Every class and color the builder writes has a layer.
            for (name2 in listOf("local", "junction", "main", "motorway")) assertTrue("roads-$name2" in ids, name2)
            for (name2 in listOf("light", "dark", "green", "other")) assertTrue("prefabs-$name2" in ids, name2)
            // Icons are drawn over the roads and under the labels.
            assertTrue(ids.indexOf("pois") in (ids.indexOfLast { it.startsWith("roads-") } + 1) until ids.indexOf("places"), "$ids")
            // The names of dealers, viewpoints and landmarks sit with the icons, under the city names.
            assertTrue(ids.indexOf("pois-names") in (ids.indexOf("pois") + 1) until ids.indexOf("places"), "$ids")
            // The builder stores every picture in one standard size, so every layer draws them at one scale.
            val iconSizes = layers.mapNotNull { it["layout"]?.jsonObject?.get("icon-size") }
            assertEquals(4, iconSizes.size)
            assertEquals(1, iconSizes.toSet().size, "$name draws pictures at more than one scale")
            // Logos sit between the icons and the names: a name wins a collision with a logo.
            assertTrue(ids.indexOf("logos") in (ids.indexOf("pois") + 1) until ids.indexOf("places"), "$ids")
            // Labels are drawn over the roads, and every font a layer names is bundled.
            assertTrue(ids.indexOf("places") > ids.indexOfLast { it.startsWith("roads-") }, "$ids")
            for (layer in layers) {
                val fonts = layer["layout"]?.jsonObject?.get("text-font")?.jsonArray?.map { it.jsonPrimitive.content } ?: continue
                for (font in fonts) assertTrue(File("../app/src/main/assets/glyphs/$font").isDirectory, "font $font is not bundled")
            }
        }
    }

    /** Like the game's own map: every road class, junctions included, is one color; only the width tells them apart. */
    @Test
    fun every_road_class_has_the_same_single_color() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val roads = built.getValue("layers").jsonArray.map { it.jsonObject }
                .filter { it["id"]!!.jsonPrimitive.content.startsWith("roads-") }
            assertEquals(4, roads.size, name)
            val colors = roads.map { it.getValue("paint").jsonObject.getValue("line-color").jsonPrimitive.content }.toSet()
            assertEquals(1, colors.size, "$name road colors: $colors")
            assertTrue(roads.none { "line-gap-width" in it.getValue("paint").jsonObject }, "$name fill has a gap")
            // The outline is a separate layer per class: a band beside the fill, of one darker color.
            val casings = built.getValue("layers").jsonArray.map { it.jsonObject }.filter { it["id"]!!.jsonPrimitive.content.startsWith("casing-") }
            assertEquals(4, casings.size, name)
            assertTrue(casings.all { "line-gap-width" in it.getValue("paint").jsonObject }, "$name casing has no gap width")
            assertEquals(1, casings.map { it.getValue("paint").jsonObject.getValue("line-color").jsonPrimitive.content }.toSet().size, name)
        }
    }

    /** The setting shows or hides secret roads by layer id, so the layers that draw them must be exactly the prefixed ones. */
    @Test
    fun the_layers_that_draw_secret_roads_are_exactly_the_ones_the_setting_switches() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val layers = built.getValue("layers").jsonArray.map { it.jsonObject }
            val ids = { of: List<kotlinx.serialization.json.JsonObject> -> of.map { it.getValue("id").jsonPrimitive.content } }
            // A layer for secret roads asks for the attribute; every other road layer asks for its absence (`!`).
            val drawing = layers.filter { layer ->
                val filter = layer["filter"]?.toString() ?: ""
                layer["source-layer"]?.jsonPrimitive?.content == "roads" && "\"secret\"" in filter && "\"!\"" !in filter
            }
            val switched = layers.filter { it.getValue("id").jsonPrimitive.content.startsWith(VectorStyle.SECRET_ROAD_LAYER_PREFIX) }
            assertEquals(4, drawing.size, "$name: one per road class")
            assertEquals(ids(drawing), ids(switched), name)
        }
    }

    /** A setting shows or hides the one layer of traffic lights and another that of speed cameras, so no other layer may draw them, nor these anything else. */
    @Test
    fun only_the_layers_the_settings_switch_draw_traffic_lights_and_speed_cameras() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val filters = built.getValue("layers").jsonArray.map { it.jsonObject }
                .filter { it["source-layer"]?.jsonPrimitive?.content == "logos" }
                .associate { it.getValue("id").jsonPrimitive.content to it["filter"].toString() }
            val light = """["get","logo"],"traffic-light"]"""
            val camera = """["get","logo"],"speed-camera"]"""
            val expected = mapOf(
                VectorStyle.TRAFFIC_LIGHT_LAYER to """["==",$light""",
                VectorStyle.SPEED_CAMERA_LAYER to """["==",$camera""",
                "logos" to """["all",["!=",$light,["!=",$camera]""",
            )
            assertEquals(expected, filters, name)
        }
    }

    /** The route line is put under this layer: over every road and building, under every icon and name. */
    @Test
    fun icons_and_names_are_the_top_layers_from_the_one_the_route_goes_under() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val layers = built.getValue("layers").jsonArray.map { it.jsonObject }
            val (above, below) = layers.withIndex().partition { (i, _) ->
                i >= layers.indexOfFirst { it.getValue("id").jsonPrimitive.content == VectorStyle.FIRST_ICON_LAYER }
            }
            assertTrue(above.isNotEmpty() && above.all { it.value.getValue("type").jsonPrimitive.content == "symbol" }, name)
            assertTrue(below.isNotEmpty() && below.none { it.value.getValue("type").jsonPrimitive.content == "symbol" }, name)
        }
    }

    /** A road over another is drawn again over everything on the ground, the lowest level first, and near a crossing in the shade of its rise. */
    @Test
    fun roads_over_other_roads_are_drawn_over_them_and_shaded_near_the_crossing() {
        for (name in listOf("light", "dark")) {
            val built = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val layers = built.getValue("layers").jsonArray.map { it.jsonObject }
            val ids = layers.map { it.getValue("id").jsonPrimitive.content }
            val classes = listOf("local", "junction", "main", "motorway")
            val lastOnGround = maxOf(ids.indexOf("roads-motorway"), ids.indexOf("secret-roads-motorway"))
            var previous = lastOnGround
            for (level in 1..3) {
                for (part in listOf("casing", "roads", "fades")) {
                    for (c in classes) {
                        val id = "elevated-$part-$c-$level"
                        assertTrue(id in ids, "$name $id")
                        // The casings of a level, then its roads, then their shades: a casing never runs over a road of its own level.
                        assertTrue(ids.indexOf(id) > previous, "$name $id is out of order")
                        val filter = layers[ids.indexOf(id)].getValue("filter").toString()
                        assertTrue("\"level\"" in filter && "\"$level\"" in filter, "$name $id: $filter")
                        if (part != "fades") assertTrue("\"!\"" in filter, "$name $id leaves secret roads to their own layers")
                    }
                    previous = ids.indexOf("elevated-$part-motorway-$level")
                }
            }
            assertTrue(previous < ids.indexOf("buildings-3d"), "$name: the walls of buildings stand over the roads")
            fun paint(id: String) = layers[ids.indexOf(id)].getValue("paint").jsonObject
            for (c in classes) {
                val shade = paint("fades-$c")
                assertTrue(ids.indexOf("fades-$c") in ids.indexOf("roads-motorway") + 1 until ids.indexOf("elevated-casing-local-1"), "$name $c")
                // A road on the ground ends round and its shade flat: a round shade under the flat ones colors the tip.
                val ends = layers[ids.indexOf("fades-ends-$c")]
                assertTrue(ids.indexOf("fades-ends-$c") in ids.indexOf("roads-motorway") + 1 until ids.indexOf("fades-local"), "$name $c")
                assertEquals(shade, ends["paint"], "$name $c")
                assertEquals(layers[ids.indexOf("fades-$c")]["filter"], ends["filter"], "$name $c")
                fun cap(id: String) = layers[ids.indexOf(id)].getValue("layout").jsonObject["line-cap"]
                assertEquals(cap("roads-$c"), cap("fades-ends-$c"), "$name $c")
                for (level in 1..3) {
                    // A road keeps its look from the ground onto a bridge, or its line would break where the level begins.
                    for (part in listOf("casing", "roads")) assertEquals(paint("$part-$c"), paint("elevated-$part-$c-$level"), "$name $part $c")
                    assertEquals(shade, paint("elevated-fades-$c-$level"), "$name $c")
                }
                // The shade covers the road and no more, and where it has faded out it is the road.
                val road = paint("roads-$c")
                assertEquals(road["line-width"], shade["line-width"], "$name $c")
                val stops = shade.getValue("line-color").jsonArray
                assertEquals(road["line-color"], stops[stops.indexOfFirst { it.toString() == "0" } + 1], "$name $c")
            }
        }
    }

    /** A layer the types do not name would be drawn on all of them, and a name without a layer would do nothing. */
    @Test
    fun each_type_of_the_map_shows_its_own_layers_of_the_ground() {
        fun shown(type: MapType) = VectorStyle.groundLayers(type).filterValues { it }.keys
        assertEquals(setOf("land-plain"), shown(MapType.PLAIN))
        assertEquals(setOf("land", "contours"), shown(MapType.ELEVATION))
        assertEquals(setOf("land", "contours", VectorStyle.HILLSHADE_LAYER), shown(MapType.TERRAIN))
        for (name in listOf("light", "dark")) {
            val layers = Json.parseToJsonElement(template(name)).jsonObject.getValue("layers").jsonArray.map { it.jsonObject }
            val ground = layers.filter { it["source-layer"]?.jsonPrimitive?.content == "contours" || it["source"]?.jsonPrimitive?.content == VectorStyle.HEIGHTS }
            assertEquals(VectorStyle.groundLayers(MapType.PLAIN).keys, ground.map { it.getValue("id").jsonPrimitive.content }.toSet(), name)
        }
    }

    /** The slopes are shaded from the heights beside the package, and without them the map is the same but for that. */
    @Test
    fun the_shading_is_there_only_with_heights() {
        val heights = path.removeSuffix(".pmtiles") + ".heights.pmtiles"
        for (name in listOf("light", "dark")) {
            val with = Json.parseToJsonElement(VectorStyle.build(template(name), path, heights)).jsonObject
            val without = Json.parseToJsonElement(VectorStyle.build(template(name), path)).jsonObject
            val source = with.getValue("sources").jsonObject.getValue(VectorStyle.HEIGHTS).jsonObject
            assertEquals("pmtiles://file://$heights", source.getValue("url").jsonPrimitive.content)
            assertEquals("raster-dem", source.getValue("type").jsonPrimitive.content)
            assertEquals(setOf(VectorStyle.SOURCE), without.getValue("sources").jsonObject.keys)
            val layers = with.getValue("layers").jsonArray
            val ids = layers.map { it.jsonObject.getValue("id").jsonPrimitive.content }
            // Over the bands it shades, under the water, which is level.
            assertEquals(listOf("contours", VectorStyle.HILLSHADE_LAYER, "water"), ids.subList(3, 6), name)
            assertEquals(layers.filterIndexed { i, _ -> i != 4 }, without.getValue("layers").jsonArray.toList(), name)
            assertFalse("{{" in with.toString() || "{{" in without.toString(), name)
        }
    }

    private fun base(extra: String = "", source: String = """{"type":"vector","url":"{{TILES_URL}}"}""", layer: String = """{"id":"b","type":"background"}""") =
        """{"version":8,$extra"sources":{"map":$source},"layers":[$layer]}"""

    @Test
    fun a_template_that_could_reach_the_network_is_refused() {
        VectorStyle.build(base(), path) // the minimal form is fine
        VectorStyle.build(base("\"glyphs\":\"${VectorStyle.GLYPHS}\","), path) // so is the bundled glyph location
        val bad = mapOf(
            "glyphs" to base("\"glyphs\":\"https://example.com/{fontstack}/{range}.pbf\","),
            "other local glyphs" to base("\"glyphs\":\"asset://elsewhere/{fontstack}/{range}.pbf\","),
            "sprite" to base("\"sprite\":\"https://example.com/sprite\","),
            "remote url" to base(source = """{"type":"vector","url":"https://example.com/tiles.json"}"""),
            "tile list" to base(source = """{"type":"vector","url":"{{TILES_URL}}","tiles":["https://example.com/{z}/{x}/{y}.pbf"]}"""),
            "raster source" to base(source = """{"type":"raster","url":"{{TILES_URL}}"}"""),
            "no url" to base(source = """{"type":"vector"}"""),
            "another layer source" to base(layer = """{"id":"x","type":"fill","source":"other","source-layer":"roads"}"""),
            "version 7" to base().replace("\"version\":8", "\"version\":7"),
            "two sources" to base().replace("\"sources\":{", "\"sources\":{\"extra\":{\"type\":\"geojson\",\"data\":\"https://example.com/a.json\"},"),
            "remote heights" to base().replace("\"sources\":{", "\"sources\":{\"heights\":{\"type\":\"raster-dem\",\"url\":\"https://example.com/a.json\"},"),
            "heights of another type" to base().replace("\"sources\":{", "\"sources\":{\"heights\":{\"type\":\"vector\",\"url\":\"{{HEIGHTS_URL}}\"},"),
            "no sources" to """{"version":8,"layers":[]}""",
            "no layers" to """{"version":8,"sources":{"map":{"type":"vector","url":"{{TILES_URL}}"}}}""",
        )
        for ((why, template) in bad) {
            assertFailsWith<Exception>(why) { VectorStyle.build(template, path) }
        }
        assertFailsWith<Exception> { VectorStyle.build("not json", path) }
    }

    @Test
    fun only_a_plain_absolute_package_path_becomes_a_source_url() {
        assertEquals("pmtiles://file://$path", VectorStyle.sourceUrl(path))
        for (bad in listOf(
            "relative/x.pmtiles", "/a/../b.pmtiles", "/a/b.png", "/a b/x.pmtiles", "/a/x.pmtiles?x=1",
            "/a/x.pmtiles#f", "/a/%2e%2e/x.pmtiles", "/a/\"x.pmtiles", "http://example.com/x.pmtiles", "/a/b\\c.pmtiles", "",
        )) {
            assertFailsWith<IllegalArgumentException>(bad) { VectorStyle.sourceUrl(bad) }
        }
    }
}
