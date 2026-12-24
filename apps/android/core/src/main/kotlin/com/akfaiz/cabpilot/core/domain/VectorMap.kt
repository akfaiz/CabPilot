package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.Serializable
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.tan

/**
 * The map package (docs/protocol/map-package.md): the synthetic Mercator projection and the
 * manifest of the `.pmtiles` that MapLibre draws.
 */

const val EARTH_RADIUS_M = 6_378_137.0
const val WORLD_SPAN_M = 2.0 * PI * EARTH_RADIUS_M

data class LonLat(val lon: Double, val lat: Double)
data class GamePoint(val x: Double, val z: Double)

/** The synthetic longitude and latitude of an extent's edges, degrees. */
data class LonLatBounds(val west: Double, val south: Double, val east: Double, val north: Double)

/** Where the live truck is drawn: synthetic longitude and latitude, and a compass bearing (clockwise from north). */
data class LiveMarker(val lon: Double, val lat: Double, val bearingDegrees: Double)

/**
 * `cabpilot-mercator-v1`: a square game extent placed on the Web Mercator plane with its center at
 * longitude 0, latitude 0, one game meter per Mercator meter, north up. For drawing only; same
 * rules as Rust's map-tiles and the same shared fixture (docs/protocol/fixtures/mercator.json).
 * A point outside the extent has no longitude, latitude or tile; it is never clamped.
 */
@Serializable
data class MercatorProjection(
    val type: String,
    val originX: Double,
    val originZ: Double,
    val span: Double,
    val zPositive: String = "south",
    val earthRadiusM: Double = EARTH_RADIUS_M,
) {
    init {
        require(type == "cabpilot-mercator-v1" && zPositive == "south") { "unsupported projection" }
        require(earthRadiusM == EARTH_RADIUS_M) { "unsupported earth radius" }
        require(originX.isFinite() && originZ.isFinite() && span.isFinite() && span > 0) { "invalid projection" }
    }

    val centerX get() = originX + span / 2
    val centerZ get() = originZ + span / 2

    fun contains(x: Double, z: Double): Boolean {
        val u = x - originX
        val v = z - originZ
        return u.isFinite() && v.isFinite() && u >= 0 && u < span && v >= 0 && v < span
    }

    fun toLonLat(x: Double, z: Double): LonLat? {
        if (!contains(x, z)) return null
        val mx = x - centerX
        val my = -(z - centerZ)
        return LonLat(
            Math.toDegrees(mx / EARTH_RADIUS_M),
            Math.toDegrees(2.0 * atan(exp(my / EARTH_RADIUS_M)) - PI / 2),
        )
    }

    /**
     * The extent's edges on the synthetic globe. The far edges (`origin + span`) are outside the extent
     * by the half-open rule but are where the map ends, which is what a camera needs.
     */
    fun lonLatBounds(): LonLatBounds = lonLatBounds(HomeBox(originX, originZ, originX + span, originZ + span))

    /** The edges of a box inside the extent. */
    fun lonLatBounds(box: HomeBox): LonLatBounds {
        fun lon(x: Double) = Math.toDegrees((x - centerX) / EARTH_RADIUS_M)
        fun lat(z: Double) = Math.toDegrees(2.0 * atan(exp(-(z - centerZ) / EARTH_RADIUS_M)) - PI / 2)
        return LonLatBounds(lon(box.minX), lat(box.maxZ), lon(box.maxX), lat(box.minZ))
    }

    fun fromLonLat(lon: Double, lat: Double): GamePoint? {
        if (!lon.isFinite() || !lat.isFinite() || Math.abs(lat) >= 90.0) return null
        val mx = Math.toRadians(lon) * EARTH_RADIUS_M
        val my = EARTH_RADIUS_M * ln(tan(PI / 4 + Math.toRadians(lat) / 2))
        val x = mx + centerX
        val z = centerZ - my
        return if (contains(x, z)) GamePoint(x, z) else null
    }

    /** Fractional tile coordinates at [zoom] (XYZ, row 0 is the northern edge), or null outside the extent. */
    fun tilePosition(x: Double, z: Double, zoom: Int): MapPixel? {
        require(zoom in 0..MAX_MAP_ZOOM)
        if (!contains(x, z)) return null
        val n = (1 shl zoom).toDouble()
        val mx = x - centerX
        val my = -(z - centerZ)
        return MapPixel((mx + WORLD_SPAN_M / 2) / WORLD_SPAN_M * n, (WORLD_SPAN_M / 2 - my) / WORLD_SPAN_M * n)
    }

    fun tileOf(x: Double, z: Double, zoom: Int): TileId? =
        tilePosition(x, z, zoom)?.let { TileId(zoom, floor(it.x).toInt(), floor(it.y).toInt()) }
}

/** The part of the map that is the game's own, in game meters. */
@Serializable
data class HomeBox(val minX: Double, val minZ: Double, val maxX: Double, val maxZ: Double)

@Serializable
data class VectorTiles(
    val format: String,
    val compression: String,
    val extent: Int,
    val scheme: String,
    val minZoom: Int,
    val maxZoom: Int,
)

/** The one version of the map package this app reads: `schemaVersion` of its manifest. */
const val MAP_SCHEMA_VERSION = 1

@Serializable
data class VectorManifest(
    val schemaVersion: Int,
    val mapId: String,
    val game: String,
    val module: String,
    val buildMode: String,
    val gameVersion: String?,
    val parserVersion: String,
    val layerSchemaRevision: Int,
    val projection: MercatorProjection,
    val tiles: VectorTiles,
    val layers: List<String>,
    val tileCount: Long,
    val packageSize: Long,
    val sha256: String,
    val capabilities: List<String>,
    val warnings: List<String>,
    /** The identity of the mods and files the package was built from: the live match. */
    val sourceMapId: String,
    /** The game profile the package was built for. A label for the person and for [chooseSavedMap]. */
    val profile: ProfileRef,
    /** What to show first when the package goes on far past the game's own map; absent when it does not. */
    val home: HomeBox? = null,
) {
    init {
        require(schemaVersion == MAP_SCHEMA_VERSION) { "unsupported map schema" }
        require(mapId.isNotBlank() && mapId.length <= 200)
        require(sha256.matches(Regex("[0-9a-f]{64}"))) { "invalid package digest" }
        require(packageSize > 0 && tileCount >= 0)
        require(tiles.format == "mvt" && tiles.compression == "gzip" && tiles.scheme == "xyz") { "unsupported tile format" }
        require(tiles.extent in 256..16384)
        require(tiles.minZoom in 0..MAX_MAP_ZOOM && tiles.maxZoom in tiles.minZoom..MAX_MAP_ZOOM)
    }

    /** The edges of [home], or of the whole extent without one that makes sense. */
    fun homeBounds(): LonLatBounds {
        val end = projection.originX + projection.span to projection.originZ + projection.span
        val box = home?.takeIf {
            it.minX < it.maxX && it.minZ < it.maxZ &&
                it.minX >= projection.originX && it.minZ >= projection.originZ && it.maxX <= end.first && it.maxZ <= end.second
        }
        return if (box == null) projection.lonLatBounds() else projection.lonLatBounds(box)
    }

    /** The package's ETag on the LAN API: its SHA-256 in quotes. */
    val etag get() = "\"$sha256\""

    /** The game runs the mods and files this package was built from. */
    fun matchesMap(snapshot: TelemetrySnapshot?): Boolean =
        snapshot != null && snapshot.game.wire == game && snapshot.sourceMapId == sourceMapId

    /**
     * The marker to draw, or null. The gate is [livePosition]; the rest is only the change of
     * coordinates, so no pose can reach the screen that the identity and extent rules refused.
     */
    fun liveMarker(snapshot: TelemetrySnapshot?, fresh: Boolean): LiveMarker? {
        val pose = livePosition(snapshot, fresh) ?: return null
        val at = projection.toLonLat(pose.x, pose.z) ?: return null
        return LiveMarker(at.lon, at.lat, compassBearingDegrees(pose.headingRad))
    }

    /** Unknown, stale, mismatched, non-finite or out-of-extent poses must never become live markers. */
    fun livePosition(snapshot: TelemetrySnapshot?, fresh: Boolean): Position? {
        if (!fresh || !matchesMap(snapshot)) return null
        val p = snapshot?.position ?: return null
        return p.takeIf { it.headingRad.isFinite() && projection.contains(it.x, it.z) }
    }
}
