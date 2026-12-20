package com.akfaiz.cabpilot.core

import java.io.File
import java.io.IOException
import java.security.MessageDigest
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

/**
 * True only if [file] has exactly [size] bytes and the lowercase hex SHA-256 [sha256]. Used before any
 * package is opened (the archive reader, or the map renderer). [checkCancelled] runs on each chunk.
 */
fun fileMatchesDigest(file: File, size: Long, sha256: String, checkCancelled: () -> Unit = {}): Boolean {
    if (!file.isFile || file.length() != size) return false
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().buffered().use { input ->
        val buffer = ByteArray(64 * 1024)
        while (true) {
            checkCancelled()
            val n = input.read(buffer)
            if (n < 0) break
            digest.update(buffer, 0, n)
        }
    }
    val hex = digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
    return hex == sha256 && file.length() == size
}

/** A digest-named cache: neither the remote map id nor any remote filename becomes a local path. */
class MapFiles(private val dir: File, manifest: VectorManifest) {
    private val packageSize = manifest.packageSize
    private val sha256 = manifest.sha256

    val packageFile = File(dir, "$sha256.pmtiles")
    val partialFile = File(dir, "$sha256.pmtiles.partial")

    fun prepare() {
        if (!dir.isDirectory && !dir.mkdirs()) throw IOException("Cannot create map cache")
    }

    /** Check size and hash before handing any file to the archive reader or the renderer. [checkCancelled] runs on each chunk. */
    fun matches(file: File, checkCancelled: () -> Unit = {}): Boolean =
        fileMatchesDigest(file, packageSize, sha256, checkCancelled)

    /** Publish only after verification. Rename within one app-private directory. */
    fun finish(checkCancelled: () -> Unit = {}): File {
        if (!matches(partialFile, checkCancelled)) {
            partialFile.delete()
            throw IOException("Map package failed its SHA-256 or size check")
        }
        checkCancelled()
        if (!partialFile.renameTo(packageFile)) throw IOException("Cannot publish the verified map")
        return packageFile
    }
}
