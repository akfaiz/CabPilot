package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.ui.theme.CabType

/** A button is at least this wide, at the usual text size, and this high: it is hit without looking for long. */
private val ButtonWidth = 76.dp
private val ButtonHeight = 72.dp
private val Gap = 8.dp

/** Draws the buttons of a [ButtonGrid] elsewhere than in their cells, as while one is dragged. */
interface GridPlaces {
    /** The cells of the grid, in the order of its buttons and in its own pixels. */
    fun laid(cells: List<IntRect>)

    /** Where [button] is drawn now, when its cell is at [cell]. */
    fun place(button: BoxButton, cell: IntOffset): IntOffset

    /** Whether [button] is drawn over the others. */
    fun above(button: BoxButton): Boolean
}

/**
 * The buttons of the button box in rows, as many across as there is room for and all equally wide; a row is as high as its
 * highest. The panel, its editor and the choice of more buttons share it, so that they look the same.
 */
@Composable
fun ButtonGrid(buttons: List<BoxButton>, modifier: Modifier = Modifier, places: GridPlaces? = null, button: @Composable (BoxButton) -> Unit) {
    HudScale {
        Layout({ for (each in buttons) key(each) { Box(propagateMinConstraints = true) { button(each) } } }, modifier) { measurables, constraints ->
            val gap = Gap.roundToPx()
            val across = ((constraints.maxWidth + gap) / (ButtonWidth.toPx() * fontScale + gap)).toInt().coerceAtLeast(2)
            val width = (constraints.maxWidth - gap * (across - 1)) / across
            var top = 0
            val cells = ArrayList<IntRect>(measurables.size)
            val placeables = measurables.chunked(across).flatMap { row ->
                val height = row.maxOf { it.minIntrinsicHeight(width) }
                for (column in row.indices) cells += IntRect(IntOffset(column * (width + gap), top), IntSize(width, height))
                top += height + gap
                row.map { it.measure(Constraints.fixed(width, height)) }
            }
            places?.laid(cells)
            layout(constraints.maxWidth, (top - gap).coerceAtLeast(0)) {
                for ((index, placeable) in placeables.withIndex()) {
                    val cell = cells[index].topLeft
                    placeable.place(places?.place(buttons[index], cell) ?: cell, if (places?.above(buttons[index]) == true) 1f else 0f)
                }
            }
        }
    }
}

/** The picture and the name of a button, in the middle of its cell. */
@Composable
fun ButtonFace(button: BoxButton, ink: Color, modifier: Modifier = Modifier) {
    Column(
        modifier.heightIn(min = ButtonHeight).padding(horizontal = 4.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
    ) {
        BoxButtonGlyph(button, ink, 26.dp)
        // Hyphenated, so that a long word breaks where its language would, not at whatever letter the tile ends.
        Text(stringResource(boxButtonName(button)), style = CabType.caption.copy(hyphens = Hyphens.Auto), color = ink, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
    }
}
