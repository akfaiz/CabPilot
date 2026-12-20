package com.akfaiz.cabpilot.core.domain

import java.io.File
import kotlinx.serialization.Serializable

const val MAX_MAP_ZOOM = 24

data class TileId(val zoom: Int, val x: Int, val y: Int)
data class MapPixel(val x: Double, val y: Double)

@Serializable
data class AvailableMap(
    val mapId: String,
    val game: String?,
    val module: String?,
    val packageSize: Long,
    val sha256: String,
    /** The identity of the mods and files the package was built from. */
    val sourceMapId: String,
    /** The package format; this app reads 3 (`.pmtiles`, [VectorManifest]) and skips any other. */
    val schemaVersion: Int,
    /** The game profile the package was built for. */
    val profile: ProfileRef,
)

@Serializable
data class MapList(val maps: List<AvailableMap>)

/** A package kept on this device, with the manifest it was verified against. */
data class LocalMap(val manifest: VectorManifest, val file: File, val lastOpenedMs: Long)
