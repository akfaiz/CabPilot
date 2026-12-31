package com.akfaiz.cabpilot.core.data

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.zip.GZIPInputStream
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.longOrNull

/**
 * The parts of a map package (a PMTiles v3 archive) that the app reads itself: the metadata JSON and the
 * pictures that follow the tile data. The tiles are the renderer's to read. Every offset and length is checked
 * against the file before it is read, and nothing in the archive names a path or a URL that is opened.
 */
class PmtilesArchive private constructor(
    private val file: File,
    val metadata: JsonObject,
    /** Where the pictures begin: the end of the tile data. */
    private val picturesAt: Long,
) {
    /** A metadata value as text (a string as it is, anything else as JSON), or null if there is none. */
    fun text(name: String): String? = metadata[name]?.let { (it as? JsonPrimitive)?.content ?: it.toString() }

    private val index: JsonObject? get() = metadata[IMAGES_KEY] as? JsonObject

    /** The names of the pictures stored in the archive. */
    fun imageNames(): List<String> = index?.keys?.toList() ?: emptyList()

    /** The picture stored under [name], or null if there is none or it is longer than [maxBytes]. */
    fun image(name: String, maxBytes: Int): ByteArray? {
        val at = index?.get(name) as? JsonArray ?: return null
        if (at.size != 2) return null
        val offset = (at[0] as? JsonPrimitive)?.long ?: return null
        val length = (at[1] as? JsonPrimitive)?.long ?: return null
        if (offset < 0 || length < 0 || length > maxBytes) return null
        val start = picturesAt + offset
        if (start + length > file.length()) return null
        return RandomAccessFile(file, "r").use { f ->
            f.seek(start)
            ByteArray(length.toInt()).also { f.readFully(it) }
        }
    }

    /** Where the archive of the ground's heights is in the file, or null if there is none or it cannot be one. */
    private fun heightsAt(): LongRange? {
        val at = metadata[HEIGHTS_KEY] as? JsonArray ?: return null
        if (at.size != 2) return null
        val offset = (at[0] as? JsonPrimitive)?.longOrNull ?: return null
        val length = (at[1] as? JsonPrimitive)?.longOrNull ?: return null
        if (offset < 0 || offset > file.length() || length !in HEADER.toLong()..MAX_HEIGHTS) return null
        val start = picturesAt + offset
        return if (start + length > file.length()) null else start until start + length
    }

    /**
     * Copies the heights of the ground, a PMTiles archive inside this one, to a file of their own, because the
     * renderer opens an archive only at the start of a file. A copy already at [target] is kept. False if the
     * package has no heights.
     */
    fun copyHeights(target: File): Boolean {
        val part = heightsAt() ?: return false
        val length = part.last - part.first + 1
        if (target.isFile && target.length() == length) return true
        val temporary = File(target.path + TEMPORARY_SUFFIX)
        try {
            RandomAccessFile(file, "r").use { from ->
                from.seek(part.first)
                temporary.outputStream().use { to ->
                    val buffer = ByteArray(64 * 1024)
                    var left = length
                    while (left > 0) {
                        val n = minOf(left, buffer.size.toLong()).toInt()
                        from.readFully(buffer, 0, n)
                        to.write(buffer, 0, n)
                        left -= n
                    }
                }
            }
            if (!temporary.renameTo(target)) throw IOException("Cannot save the heights of the map")
        } finally {
            temporary.delete()
        }
        return true
    }

    companion object {
        /** The key of the metadata that says where the heights are: [offset, length] from the end of the tile data. */
        const val HEIGHTS_KEY = "cabpilot_heights"

        /** What the name of an unfinished copy of the heights ends with. */
        const val TEMPORARY_SUFFIX = ".tmp"

        /** The most the heights may take: those of the largest maps are about 70 MB. */
        private const val MAX_HEIGHTS = 128L * 1024 * 1024

        /** The key of the metadata that indexes the pictures: name to [offset, length] from the end of the tile data. */
        const val IMAGES_KEY = "cabpilot_images"

        private const val HEADER = 127
        private const val GZIP = 2
        private const val MVT = 1
        private const val MAX_METADATA = 16 * 1024 * 1024

        /** Opens [file], or throws [IllegalStateException] if it is not a PMTiles v3 archive of gzip vector tiles. */
        fun open(file: File): PmtilesArchive {
            val size = file.length()
            check(size >= HEADER) { "Not a PMTiles archive" }
            RandomAccessFile(file, "r").use { f ->
                val head = ByteArray(HEADER).also { f.readFully(it) }
                check(String(head, 0, 7, Charsets.US_ASCII) == "PMTiles" && head[7].toInt() == 3) { "Not a PMTiles v3 archive" }
                check(head[97].toInt() == GZIP && head[98].toInt() == GZIP && head[99].toInt() == MVT) {
                    "Not gzip-compressed vector tiles"
                }
                val b = ByteBuffer.wrap(head).order(ByteOrder.LITTLE_ENDIAN)
                val metadataAt = b.getLong(24)
                val metadataLength = b.getLong(32)
                val dataAt = b.getLong(56)
                val dataLength = b.getLong(64)
                check(metadataAt >= 0 && metadataLength in 1..MAX_METADATA && metadataAt + metadataLength <= size) {
                    "The metadata is not inside the file"
                }
                check(dataAt >= 0 && dataLength >= 0 && dataAt + dataLength <= size) { "The tile data is not inside the file" }
                f.seek(metadataAt)
                val packed = ByteArray(metadataLength.toInt()).also { f.readFully(it) }
                val json = GZIPInputStream(ByteArrayInputStream(packed)).use { it.readAtMost(MAX_METADATA) }
                val metadata = Json.parseToJsonElement(String(json, Charsets.UTF_8)) as? JsonObject
                    ?: error("The metadata is not an object")
                return PmtilesArchive(file, metadata, dataAt + dataLength)
            }
        }

        /** The first [limit] bytes, or all there are. `InputStream.readNBytes` does this only from Android 13 on. */
        private fun InputStream.readAtMost(limit: Int): ByteArray {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (out.size() < limit) {
                val n = read(buffer, 0, minOf(buffer.size, limit - out.size()))
                if (n < 0) break
                out.write(buffer, 0, n)
            }
            return out.toByteArray()
        }
    }
}
