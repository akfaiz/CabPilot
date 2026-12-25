package com.akfaiz.cabpilot.ui.components

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.ComposeShader
import android.graphics.Matrix
import android.graphics.PorterDuff
import android.graphics.Shader
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.LinearGradientShader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.platform.LocalDensity
import kotlin.math.abs
import kotlin.math.sqrt
import kotlin.random.Random
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/*
 * The retro dashboard's panel: dark leather, lit from above. The grain is worked out here instead of being a picture, as
 * a tile that repeats without a seam, and laid over the shades of the panel.
 */

/** The tile: so many pebbles of the grain along each side, each so many pixels wide. */
private const val PEBBLES = 44
private const val PEBBLE_PIXELS = 11
internal const val GRAIN_SIZE = PEBBLES * PEBBLE_PIXELS

/** The tile's pixels to a dp. */
private const val GRAIN_SCALE = 2f

/** How dark a crease and how bright a lit edge may be, of 255: the words on the panel are to stay the clearest thing on it. */
internal const val CREASE_ALPHA = 120
internal const val SHEEN_ALPHA = 64

private val PanelShades = listOf(Color(0xFF43464A), Color(0xFF2B2D30), Color(0xFF212326))
private val PanelStops = listOf(0f, 0.4f, 1f)

/**
 * The grain as black and white pixels that only shade what is under them: rounded pebbles of uneven size with creases
 * between them, each pebble lit on the side toward the light, at the top right.
 */
internal fun leatherGrain(): IntArray {
    val random = Random(7)
    val centerX = FloatArray(PEBBLES * PEBBLES) { 0.1f + 0.8f * random.nextFloat() }
    val centerY = FloatArray(PEBBLES * PEBBLES) { 0.1f + 0.8f * random.nextFloat() }
    val height = FloatArray(GRAIN_SIZE * GRAIN_SIZE)
    for (y in 0 until GRAIN_SIZE) for (x in 0 until GRAIN_SIZE) {
        val atX = (x + 0.5f) / PEBBLE_PIXELS
        val atY = (y + 0.5f) / PEBBLE_PIXELS
        // How much farther the second nearest center is than the nearest: nothing in a crease, most inside a pebble.
        var nearest = Float.MAX_VALUE
        var second = Float.MAX_VALUE
        for (row in atY.toInt() - 1..atY.toInt() + 1) for (column in atX.toInt() - 1..atX.toInt() + 1) {
            val pebble = row.mod(PEBBLES) * PEBBLES + column.mod(PEBBLES)
            val dx = column + centerX[pebble] - atX
            val dy = row + centerY[pebble] - atY
            val distance = sqrt(dx * dx + dy * dy)
            if (distance < nearest) {
                second = nearest
                nearest = distance
            } else if (distance < second) {
                second = distance
            }
        }
        val inside = ((second - nearest) / 0.45f).coerceAtMost(1f)
        height[y * GRAIN_SIZE + x] = inside * (2 - inside)
    }
    return IntArray(GRAIN_SIZE * GRAIN_SIZE) { index ->
        val x = index % GRAIN_SIZE
        val y = index / GRAIN_SIZE
        fun at(column: Int, row: Int) = height[row.mod(GRAIN_SIZE) * GRAIN_SIZE + column.mod(GRAIN_SIZE)]
        val towardLight = (at(x - 1, y) - at(x + 1, y)) * 0.45f + (at(x, y + 1) - at(x, y - 1)) * 0.8f
        val crease = 1 - height[index]
        val shade = towardLight * 0.55f - crease * crease * 0.75f
        val alpha = (abs(shade).coerceAtMost(1f) * if (shade > 0) SHEEN_ALPHA else CREASE_ALPHA).toInt()
        (alpha shl 24) or if (shade > 0) 0xFFFFFF else 0
    }
}

/** Made once, on the first look at the panel, and off the main thread. */
private val Grain by lazy { Bitmap.createBitmap(leatherGrain(), GRAIN_SIZE, GRAIN_SIZE, Bitmap.Config.ARGB_8888) }

/** The part of the panel that begins at [from] in a window [height] high: parts painted apart fit together. */
private class LeatherBrush(private val grain: Bitmap?, private val height: Int, private val from: Offset, private val density: Float) : ShaderBrush() {
    override fun createShader(size: Size): Shader {
        val shades = LinearGradientShader(Offset(0f, -from.y), Offset(0f, height - from.y), PanelShades, PanelStops)
        if (grain == null) return shades
        val pebbles = BitmapShader(grain, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT)
        pebbles.setLocalMatrix(Matrix().apply {
            setScale(density / GRAIN_SCALE, density / GRAIN_SCALE)
            postTranslate(-from.x, -from.y)
        })
        return ComposeShader(shades, pebbles, PorterDuff.Mode.SRC_OVER)
    }
}

/** The panel of a window this [height] in pixels, as it is from a place in the window on. It is smooth until the grain is ready. */
@Composable
internal fun rememberLeatherPanel(height: Int): (Offset) -> Brush {
    val density = LocalDensity.current.density
    val grain by produceState<Bitmap?>(null) { value = withContext(Dispatchers.Default) { Grain } }
    return remember(grain, height, density) { { from -> LeatherBrush(grain, height, from, density) } }
}
