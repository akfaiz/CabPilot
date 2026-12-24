package com.akfaiz.cabpilot.core

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.double
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.EARTH_RADIUS_M
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.MercatorProjection
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.Position
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.TileId
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.presentation.Display

class VectorMapTest {
    private val fixture = Fixtures.json("mercator.json")

    private fun projection(): MercatorProjection {
        val p = fixture.getValue("projection").jsonObject
        return MercatorProjection(
            type = p.getValue("type").jsonPrimitive.content,
            originX = p.getValue("originX").jsonPrimitive.double,
            originZ = p.getValue("originZ").jsonPrimitive.double,
            span = p.getValue("span").jsonPrimitive.double,
            earthRadiusM = p.getValue("earthRadiusM").jsonPrimitive.double,
        )
    }

    /** The same file the Rust tests read, computed by an independent Python implementation. */
    @Test
    fun every_case_of_the_shared_fixture_holds() {
        val projection = projection()
        val tolerance = fixture.getValue("tolerance").jsonObject
        val tolDegrees = tolerance.getValue("lonLatDegrees").jsonPrimitive.double
        val tolTile = tolerance.getValue("tileFraction").jsonPrimitive.double
        val tolMeters = tolerance.getValue("gameMeters").jsonPrimitive.double
        val cases = fixture.getValue("cases").jsonArray
        var inside = 0
        var outside = 0
        for (case in cases) {
            val c = case.jsonObject
            val name = c.getValue("name").jsonPrimitive.content
            val x = c.getValue("x").jsonPrimitive.double
            val z = c.getValue("z").jsonPrimitive.double
            if (!c.getValue("inside").jsonPrimitive.boolean) {
                outside++
                assertFalse(projection.contains(x, z), name)
                assertNull(projection.toLonLat(x, z), name)
                for (zoom in listOf(6, 14)) assertNull(projection.tileOf(x, z, zoom), name)
                continue
            }
            inside++
            val lonLat = assertNotNull(projection.toLonLat(x, z), name)
            assertTrue(abs(lonLat.lon - c.getValue("lon").jsonPrimitive.double) <= tolDegrees, "$name: lon ${lonLat.lon}")
            assertTrue(abs(lonLat.lat - c.getValue("lat").jsonPrimitive.double) <= tolDegrees, "$name: lat ${lonLat.lat}")
            val back = assertNotNull(projection.fromLonLat(lonLat.lon, lonLat.lat), "$name: round trip")
            assertTrue(abs(back.x - x) <= tolMeters && abs(back.z - z) <= tolMeters, "$name: round trip $back")
            for (t in c.getValue("tiles").jsonArray) {
                val tile = t.jsonObject
                val zoom = tile.getValue("zoom").jsonPrimitive.int
                val position = assertNotNull(projection.tilePosition(x, z, zoom), "$name: zoom $zoom")
                assertTrue(abs(position.x - tile.getValue("fx").jsonPrimitive.double) <= tolTile, "$name: fx ${position.x} at zoom $zoom")
                assertTrue(abs(position.y - tile.getValue("fy").jsonPrimitive.double) <= tolTile, "$name: fy ${position.y} at zoom $zoom")
                assertEquals(
                    TileId(zoom, tile.getValue("tileX").jsonPrimitive.int, tile.getValue("tileY").jsonPrimitive.int),
                    projection.tileOf(x, z, zoom),
                    "$name: tile at zoom $zoom",
                )
            }
        }
        assertTrue(cases.size >= 10 && inside >= 8 && outside >= 4, "$inside inside, $outside outside")
    }

    @Test
    fun north_is_up_and_east_is_right_and_a_bad_projection_or_point_is_refused() {
        val p = MercatorProjection("cabpilot-mercator-v1", -1000.0, -1000.0, 2000.0)
        val center = assertNotNull(p.toLonLat(0.0, 0.0))
        assertTrue(abs(center.lon) < 1e-12 && abs(center.lat) < 1e-12)
        assertTrue(assertNotNull(p.toLonLat(100.0, 0.0)).lon > 0.0)
        assertTrue(assertNotNull(p.toLonLat(0.0, -100.0)).lat > 0.0) // z grows south
        assertTrue(assertNotNull(p.toLonLat(0.0, 100.0)).lat < 0.0)
        assertNull(p.fromLonLat(Double.NaN, 0.0))
        assertNull(p.fromLonLat(0.0, 90.0))
        assertNull(p.fromLonLat(10.0, 10.0)) // lands outside the extent
        assertNull(p.toLonLat(Double.NaN, 0.0))
        assertFailsWith<IllegalArgumentException> { MercatorProjection("cabpilot-mercator-v1", 0.0, 0.0, 0.0) }
        assertFailsWith<IllegalArgumentException> { MercatorProjection("cabpilot-mercator-v1", Double.NaN, 0.0, 10.0) }
        assertFailsWith<IllegalArgumentException> { MercatorProjection("cabpilot-plane-v1", 0.0, 0.0, 10.0) }
        assertFailsWith<IllegalArgumentException> { p.tilePosition(0.0, 0.0, 25) }
    }

    /**
     * The renderer's bearing is degrees clockwise from north. Every row of the heading fixture (taken
     * from a real drive) must give the compass direction in which the truck actually moved.
     */
    @Test
    fun the_heading_fixture_rows_give_the_direction_the_truck_moved() {
        val rows = File(System.getProperty("cabpilot.fixtures"), "heading-convention.csv").readLines()
            .filter { it.isNotBlank() && !it.startsWith("#") && !it.startsWith("heading_turns") }
        assertTrue(rows.size >= 4)
        for (row in rows) {
            val (h, x0, z0, x1, z1) = row.split(",").map { it.trim().toDouble() }
            val bearing = Display.compassBearingDegrees(h * 2 * Math.PI)
            // Motion as a compass bearing: clockwise from north, with z growing south.
            val moved = (Math.toDegrees(atan2(x1 - x0, -(z1 - z0))) + 360.0) % 360.0
            val difference = abs(((bearing - moved + 540.0) % 360.0) - 180.0)
            assertTrue(difference < 12.0, "heading $h: bearing $bearing but the truck moved toward $moved")
            // The fixture documents the motion as (-sin(2 pi h), -cos(2 pi h)) in (x east, z south); a compass
            // bearing b moves (sin b, -cos b) there, so sin b = -sin(2 pi h) and cos b = cos(2 pi h).
            assertEquals(-sin(2 * Math.PI * h), sin(Math.toRadians(bearing)), 1e-9)
            assertEquals(cos(2 * Math.PI * h), cos(Math.toRadians(bearing)), 1e-9)
        }
    }

    private val manifestJson = """
        {
          "schemaVersion": 1,
          "mapId": "blake3:df616eaae212c160a0ed5f220e7e829179c5739d1e058f34ee2335a2a774c562",
          "sourceMapId": "blake3:source",
          "profile": {"id": "416C6578", "name": "Alex"},
          "game": "ets2",
          "module": "europe",
          "buildMode": "base_game",
          "gameVersion": null,
          "parserVersion": "0.1.0",
          "layerSchemaRevision": 1,
          "projection": {"type": "cabpilot-mercator-v1", "originX": -15699.0, "originZ": -6700.0, "span": 9216.0, "zPositive": "south", "earthRadiusM": 6378137.0},
          "tiles": {"format": "mvt", "compression": "gzip", "extent": 4096, "scheme": "xyz", "minZoom": 6, "maxZoom": 14},
          "layers": ["roads"],
          "tileCount": 44,
          "packageSize": 200000,
          "sha256": "da6b142a17c75d4803d906053b2de5165a61cfc44ef0c2a72ca483bc0943e6ab",
          "capabilities": ["roads"],
          "warnings": ["only a part of the map was built (--bounds)"]
        }
    """.trimIndent()

    @Test
    fun the_manifest_the_rust_builder_writes_is_read_and_a_wrong_one_is_refused() {
        val json = Json { ignoreUnknownKeys = true }
        val manifest = json.decodeFromString<VectorManifest>(manifestJson)
        assertEquals(1, manifest.schemaVersion)
        assertEquals("cabpilot-mercator-v1", manifest.projection.type)
        assertEquals(4096, manifest.tiles.extent)
        assertEquals("blake3:source", manifest.sourceMapId)
        assertEquals(ProfileRef("416C6578", "Alex"), manifest.profile)
        for (bad in listOf(
            manifestJson.replace("\"schemaVersion\": 1", "\"schemaVersion\": 2"),
            manifestJson.replace("\"mvt\"", "\"png\""),
            manifestJson.replace("\"xyz\"", "\"tms\""),
            manifestJson.replace("\"gzip\"", "\"none\""),
            manifestJson.replace("da6b142a", "DA6B142A"),
            manifestJson.replace("\"packageSize\": 200000", "\"packageSize\": 0"),
            manifestJson.replace("\"maxZoom\": 14", "\"maxZoom\": 5"),
            manifestJson.replace("\"cabpilot-mercator-v1\"", "\"cabpilot-plane-v1\""),
        )) {
            assertFailsWith<IllegalArgumentException>(bad.take(40)) { json.decodeFromString<VectorManifest>(bad) }
        }
    }

    @Test
    fun the_first_view_is_the_games_part_of_the_map_or_all_of_it_when_none_is_told() {
        val json = Json { ignoreUnknownKeys = true }
        fun with(home: String) = json.decodeFromString<VectorManifest>(manifestJson.replace("\"tileCount\"", "$home\"tileCount\""))
        val whole = with("")
        assertNull(whole.home)
        assertEquals(whole.projection.lonLatBounds(), whole.homeBounds())

        val some = with("""\"home\": {\"minX\": -14000.0, \"minZ\": -6000.0, \"maxX\": -12000.0, \"maxZ\": -5000.0}, """.replace("\\", ""))
        val bounds = some.homeBounds()
        val corner = assertNotNull(some.projection.toLonLat(-14000.0, -6000.0))
        assertEquals(corner.lon, bounds.west, 1e-12)
        assertEquals(corner.lat, bounds.north, 1e-12)
        assertTrue(bounds.east > bounds.west && bounds.north > bounds.south)

        // One outside the map, or inside out, is as good as none.
        for (bad in listOf("-99999.0" to "-12000.0", "-12000.0" to "-14000.0")) {
            val manifest = with("""\"home\": {\"minX\": ${bad.first}, \"minZ\": -6000.0, \"maxX\": ${bad.second}, \"maxZ\": -5000.0}, """.replace("\\", ""))
            assertEquals(whole.projection.lonLatBounds(), manifest.homeBounds())
        }
    }

    @Test
    fun a_manifest_must_name_its_source_and_profile_and_a_snapshot_names_a_profile_only_when_it_knows() {
        val json = Json { ignoreUnknownKeys = true }
        for (missing in listOf(
            manifestJson.replace("\"sourceMapId\": \"blake3:source\",", ""),
            manifestJson.replace("\"profile\": {\"id\": \"416C6578\", \"name\": \"Alex\"},", ""),
        )) {
            assertFailsWith<IllegalArgumentException>(missing.take(40)) { json.decodeFromString<VectorManifest>(missing) }
        }
        // A snapshot with no active map has no profile, and one that has an active map names it.
        val snapshot = """{"schemaVersion":1,"sessionId":"s","sequence":1,"timestampMs":0,"gameStatus":"driving","game":"ets2",
            "vehicle":{},"position":null,"navigation":{}""".replace("\n", "")
        assertNull(json.decodeFromString<TelemetrySnapshot>("$snapshot}").profile)
        val withProfile = json.decodeFromString<TelemetrySnapshot>("$snapshot,\"profile\":{\"id\":\"46696E6E\",\"name\":\"Finn\"}}")
        assertEquals(ProfileRef("46696E6E", "Finn"), withProfile.profile)
    }

    @Test
    fun a_pose_outside_the_extent_or_with_a_bad_heading_is_never_a_marker() {
        val manifest = Json.decodeFromString<VectorManifest>(manifestJson)
        // livePosition needs a snapshot that matches the map; the identity rules are in MapPackageTest,
        // so here only the geometry gate.
        assertTrue(manifest.projection.contains(-12000.0, -3000.0))
        assertFalse(manifest.projection.contains(-12000.0, 5000.0))
        assertNull(manifest.livePosition(null, true))
    }

    private val snapshot = { manifest: VectorManifest, x: Double, z: Double, heading: Double ->
        TelemetrySnapshot(1, "test", 1, 0, GameStatus.DRIVING, GameKind.ETS2, Vehicle(),
            Position(x, 0.0, z, 0.0, 0.0, 0.0).copy(headingRad = heading), Navigation(), sourceMapId = manifest.sourceMapId)
    }

    @Test
    fun the_marker_is_the_live_position_in_synthetic_coordinates_with_a_compass_bearing() {
        val manifest = Json.decodeFromString<VectorManifest>(manifestJson)
        val x = manifest.projection.centerX
        val z = manifest.projection.centerZ
        // At the center of the extent: longitude 0, latitude 0.
        val center = assertNotNull(manifest.liveMarker(snapshot(manifest, x, z, 0.0), true))
        assertEquals(0.0, center.lon, 1e-9)
        assertEquals(0.0, center.lat, 1e-9)
        assertEquals(0.0, center.bearingDegrees, 1e-9) // heading 0 is north
        // East is a larger longitude, north (smaller z) a larger latitude; heading pi/2 is west (270 degrees).
        val moved = assertNotNull(manifest.liveMarker(snapshot(manifest, x + 100.0, z - 100.0, Math.PI / 2), true))
        assertTrue(moved.lon > 0.0 && moved.lat > 0.0)
        assertEquals(270.0, moved.bearingDegrees, 1e-9)
        // The same gate as livePosition: stale, unmatched, out-of-extent, bad heading.
        assertNull(manifest.liveMarker(snapshot(manifest, x, z, 0.0), false))
        assertNull(manifest.liveMarker(snapshot(manifest, x, z, 0.0).copy(sourceMapId = "other"), true))
        assertNull(manifest.liveMarker(snapshot(manifest, x, z + 100_000.0, 0.0), true))
        assertNull(manifest.liveMarker(snapshot(manifest, x, z, Double.NaN), true))
        assertNull(manifest.liveMarker(null, true))
    }

    @Test
    fun the_extent_edges_in_longitude_and_latitude_match_the_corner_math() {
        val p = MercatorProjection("cabpilot-mercator-v1", -1000.0, -1000.0, 2000.0)
        val b = p.lonLatBounds()
        assertEquals(-b.west, b.east, 1e-12)
        assertEquals(-b.south, b.north, 1e-12)
        assertEquals(Math.toDegrees(1000.0 / EARTH_RADIUS_M), b.east, 1e-12)
        assertTrue(b.north > 0.0 && b.north < 0.01)
        // Inside points are strictly between the edges.
        val inside = assertNotNull(p.toLonLat(999.0, -999.0))
        assertTrue(inside.lon < b.east && inside.lat < b.north && inside.lon > b.west && inside.lat > b.south)
    }
}
