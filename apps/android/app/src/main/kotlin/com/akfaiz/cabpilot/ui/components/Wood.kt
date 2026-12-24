package com.akfaiz.cabpilot.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.PI
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random

/** The walnut panel of the retro dashboard, over the whole window. */
class Wood internal constructor(private val image: ImageBitmap, private val whole: IntSize) {
    /** Draws it in a part of the window that begins at [from], so that the grain runs on from one part to the next. */
    fun DrawScope.drawWood(from: Offset = Offset.Zero) = drawImage(image, dstOffset = IntOffset(-from.x.roundToInt(), -from.y.roundToInt()), dstSize = whole)
}

/** The panel for a window of this [size]; null while it is not [shown]. It is drawn once, and smaller than it is shown: grain is soft. */
@Composable
fun rememberWood(size: IntSize, shown: Boolean): Wood? = remember(size, shown) {
    if (!shown || size.width <= 0 || size.height <= 0) return@remember null
    val image = ImageBitmap((size.width / SMALLER).coerceAtLeast(1), (size.height / SMALLER).coerceAtLeast(1))
    CanvasDrawScope().draw(Density(1f), LayoutDirection.Ltr, Canvas(image), Size(image.width.toFloat(), image.height.toFloat())) { walnut() }
    Wood(image, size)
}

private const val SMALLER = 2
private const val GRAIN_EVERY = 5f
private const val GRAIN_STEP = 12f

private val Walnut = listOf(Color(0xFF4B2D1B), Color(0xFF3C2315), Color(0xFF52321E), Color(0xFF402617), Color(0xFF4A2C1A), Color(0xFF362013))
private val GrainDark = Color(0xFF1C0F08)
private val GrainLight = Color(0xFF8A5A36)

private fun DrawScope.walnut() {
    // Always the same tree.
    val random = Random(7)
    drawRect(Brush.verticalGradient(Walnut))
    var y = -40f
    while (y < size.height + 40f) {
        val line = Path()
        var x = 0f
        while (x <= size.width + GRAIN_STEP) {
            val at = y + bend(x, y)
            if (x == 0f) line.moveTo(x, at) else line.lineTo(x, at)
            x += GRAIN_STEP
        }
        val color = if (random.nextInt(4) == 0) GrainLight.copy(alpha = 0.10f + random.nextFloat() * 0.10f) else GrainDark.copy(alpha = 0.12f + random.nextFloat() * 0.28f)
        drawPath(line, color, style = Stroke(0.6f + random.nextFloat() * 1.8f))
        y += GRAIN_EVERY * (0.4f + random.nextFloat() * 1.2f)
    }
    // Lacquer: a light from above, and darker towards the edge.
    drawRect(Brush.verticalGradient(0f to Color(0x24FFE2BD), 0.35f to Color.Transparent, 1f to Color(0x59000000)))
}

/** How far the grain is bent at a place: neighbors nearly alike, so the lines never cross. */
private fun bend(x: Float, y: Float): Float {
    fun wave(length: Float, shift: Float) = sin(2 * PI.toFloat() * x / length + shift)
    return 11f * wave(760f, y / 90f) + 4f * wave(290f, y / 55f)
}
