package com.akfaiz.cabpilot.ui.map

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import com.akfaiz.cabpilot.core.data.PmtilesArchive
import java.io.File

/**
 * The company logos stored in a map package, in its archive (PNG by company name, after the tile data). The `logos` layer of the
 * styles names each logo as `logo-<name>`. They are the game's own pictures, extracted on the PC when the map was built
 *; they are in the user's map file and not in the app.
 */
internal object CompanyLogos {
    /** What the styles put before the company name in `icon-image`. */
    const val PREFIX = "logo-"

    /** Most logos read; a map holds about a thousand, one of a large mod two. */
    private const val MAX_LOGOS = 4_000

    /** The largest picture decoded, in bytes of PNG: the game's logos are a few KB. */
    private const val MAX_PNG_BYTES = 256 * 1024

    /** Every logo of the package at [file], by image name. A package without pictures, or a damaged one, has none. */
    fun load(file: File): Map<String, Bitmap> {
        val out = LinkedHashMap<String, Bitmap>()
        val archive = try {
            PmtilesArchive.open(file)
        } catch (_: IllegalStateException) {
            return out
        } catch (_: java.io.IOException) {
            return out
        }
        for (name in archive.imageNames().take(MAX_LOGOS)) {
            val data = try {
                archive.image(name, MAX_PNG_BYTES)
            } catch (_: java.io.IOException) {
                null
            } ?: continue
            val bitmap = BitmapFactory.decodeByteArray(data, 0, data.size) ?: continue
            out[PREFIX + name] = bitmap
        }
        return out
    }
}
