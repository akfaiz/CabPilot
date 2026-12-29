package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.presentation.Display

/*
 * What the readings have in common where they stand together on one card, in the panel and in the LCD layout, and how all of
 * them fit themselves to the room.
 */

/** The readings grow with the text size setting no further than this: the figures are large to begin with. */
private const val LARGEST = 1.3f

/** However short of room, no smaller than this. */
private const val SMALLEST = 0.6f

/** The readings take no more than this share of the height. */
private const val HEIGHT_SHARE = 0.5f

/** How much larger than usual readings of [width] by [height] are to be here, as [GaugeCluster] says. */
@Composable
internal fun BoxWithConstraintsScope.fittedScale(width: Dp, height: Dp, share: Float): Float =
    minOf(LocalDensity.current.fontScale.coerceIn(1f, LARGEST) * share, maxWidth / width, maxHeight * HEIGHT_SHARE / height).coerceAtLeast(SMALLEST)

/**
 * One card with all the readings, [width] by [height] at its usual size, fitted to the room. [content] is
 * told how much larger than usual it is to be, and how far what stands on the card is dimmed.
 */
@Composable
internal fun FittedReadings(width: Dp, height: Dp, share: Float, fresh: Boolean, modifier: Modifier, content: @Composable (Float, State<Float>) -> Unit) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) { content(fittedScale(width, height, share), freshVisibility(fresh)) }
}

/** The limit's sign beside the speed, and where the speed is hidden. */
internal val SignBeside = 38.dp
internal val SignAlone = 56.dp

/** What one of the engine's bars stands for. */
internal const val RPM_BAR = 100

private const val TANK_PARTS = 8

/** How full the tank is, in parts with a [gap] between two. Never without a part: an empty bar would look like one with nothing to say. */
@Composable
internal fun TankBar(percent: Int, lit: Color, off: Color, height: Dp, gap: Dp) {
    Canvas(Modifier.fillMaxWidth().height(height)) {
        val full = Display.tankParts(percent, TANK_PARTS)
        val between = gap.toPx()
        val part = (size.width - between * (TANK_PARTS - 1)) / TANK_PARTS
        for (index in 0 until TANK_PARTS) drawRect(if (index < full) lit else off, Offset((part + between) * index, 0f), Size(part, size.height))
    }
}
