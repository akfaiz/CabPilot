package com.akfaiz.cabpilot.ui.settings

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.VectorConverter
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import androidx.compose.ui.unit.toOffset
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.ButtonFace
import com.akfaiz.cabpilot.ui.components.ButtonGrid
import com.akfaiz.cabpilot.ui.components.GridPlaces
import com.akfaiz.cabpilot.ui.components.MapIcon
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.boxButtonName
import com.akfaiz.cabpilot.ui.components.face
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** The same list with the button at [from] put at [to]. */
internal fun List<BoxButton>.moved(from: Int, to: Int): List<BoxButton> = toMutableList().apply { add(to, removeAt(from)) }

/** The cell [point] is in; the last one for the free room after it, and null between two. */
internal fun cellAt(cells: List<IntRect>, point: IntOffset): Int? {
    val last = cells.lastOrNull() ?: return null
    if (point.y >= last.top && point.x >= last.right) return cells.lastIndex
    return cells.indexOfFirst { it.contains(point) }.takeIf { it >= 0 }
}

/**
 * The panel's [shown] buttons as they stand there, to be dragged into another order or taken off; none of them presses
 * anything. Everything acts at once, so there is nothing to save or to take back.
 */
@Composable
internal fun ButtonGridEditor(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit, modifier: Modifier = Modifier) {
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val drag = remember(scope, haptics) { GridDrag(scope, haptics) }
    SideEffect { drag.follow(shown, onChange) }
    // Held near the edge of the panel, a button takes the panel along.
    LaunchedEffect(drag, drag.button) { while (drag.button != null) withFrameNanos { drag.scrolled(scroll.dispatchRawDelta(drag.pull(scroll))) } }
    Column(modifier) {
        Text(
            stringResource(if (shown.isEmpty()) R.string.button_box_empty else R.string.button_box_order_hint),
            Modifier.padding(start = 10.dp, end = 10.dp, bottom = 6.dp), style = CabType.note, color = Cab.colors.inkQuiet,
        )
        Column(Modifier.weight(1f, fill = false).verticalScroll(scroll).padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = 10.dp)) {
            ButtonGrid(shown, Modifier.dragged(drag, scroll), drag) { button -> MovableButton(button, shown, held = drag.button == button, onChange) }
            if (shown != BoxButton.Defaults) {
                ActionButton(
                    stringResource(R.string.settings_widgets_defaults), { onChange(BoxButton.Defaults) },
                    Modifier.align(Alignment.CenterHorizontally).padding(top = 10.dp), kind = ActionKind.QUIET,
                )
            }
        }
    }
}

/** Takes the button under a finger along with it. Where the panel scrolls, the finger rests on the button first. */
private fun Modifier.dragged(drag: GridDrag, scroll: ScrollState): Modifier = pointerInput(drag, scroll) {
    awaitEachGesture {
        // The cross of a button takes the finger that lands on it.
        val down = awaitFirstDown()
        val held = if (scroll.maxValue > 0) awaitLongPressOrCancellation(down.id) else awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() }
        if (held == null || !drag.start(down.position)) return@awaitEachGesture
        try {
            drag.moveTo(held.position)
            drag(held.id) {
                it.consume()
                drag.moveTo(it.position)
            }
        } finally {
            drag.end()
        }
    }
}

/** A button in its place, with a cross to take it off the panel. A screen reader has the moves as actions of the button. */
@Composable
private fun MovableButton(button: BoxButton, shown: List<BoxButton>, held: Boolean, onChange: (List<BoxButton>) -> Unit) {
    val colors = Cab.colors
    val index = shown.indexOf(button)
    val name = stringResource(boxButtonName(button))
    val earlier = stringResource(R.string.button_box_earlier, name)
    val later = stringResource(R.string.button_box_later, name)
    val remove = stringResource(R.string.button_box_remove, name)
    Box {
        Box(
            Modifier.fillMaxSize()
                .clearAndSetSemantics {
                    contentDescription = name
                    customActions = listOfNotNull(
                        if (index > 0) CustomAccessibilityAction(earlier) { onChange(shown.moved(index, index - 1)); true } else null,
                        if (index < shown.lastIndex) CustomAccessibilityAction(later) { onChange(shown.moved(index, index + 1)); true } else null,
                    )
                }
                .face(CabShapes.button, if (held) colors.accentSoft else colors.soft, elevation = if (held) 8.dp else 0.dp),
            contentAlignment = Alignment.Center,
        ) { ButtonFace(button, if (held) colors.onAccentSoft else colors.ink) }
        // It hangs over the corner, clear of the picture.
        if (!held) {
            Box(
                Modifier.align(Alignment.TopEnd).offset(12.dp, (-12).dp).size(40.dp).clip(CircleShape)
                    .clickable(role = Role.Button) { onChange(shown - button) }
                    .semantics { contentDescription = remove },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(22.dp).background(colors.ink, CircleShape), contentAlignment = Alignment.Center) { MapIcon(R.drawable.ic_close, colors.card, 14.dp) }
            }
        }
    }
}

/** A button being dragged over the grid. It takes the cell its middle comes into, and the others make room. */
private class GridDrag(private val scope: CoroutineScope, private val haptics: HapticFeedback) : GridPlaces {
    var button by mutableStateOf<BoxButton?>(null)
        private set

    /** Where the dragged button is drawn. */
    private var at by mutableStateOf(IntOffset.Zero)

    /** The one that was dragged last: it stays over the others on its way to its cell. */
    private var top: BoxButton? = null
    private var cells: List<IntRect> = emptyList()
    private val places = HashMap<BoxButton, Animatable<IntOffset, AnimationVector2D>>()

    /** Where the finger is on the grid, once it has moved, and where on the button it took hold. */
    private var finger: Offset? = null
    private var grip = Offset.Zero

    private var order: List<BoxButton> = emptyList()
    private var change: (List<BoxButton>) -> Unit = {}

    override fun laid(cells: List<IntRect>) {
        this.cells = cells
    }

    override fun place(button: BoxButton, cell: IntOffset): IntOffset {
        if (button == this.button) return at
        val place = places.getOrPut(button) { Animatable(cell, IntOffset.VectorConverter) }
        if (place.targetValue != cell) scope.launch { place.animateTo(cell) }
        return place.value
    }

    override fun above(button: BoxButton): Boolean = button == top

    fun follow(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit) {
        // While dragging, the order here is ahead of the one that is kept until that has come round.
        if (button == null) order = shown
        places.keys.retainAll(shown.toSet())
        change = onChange
    }

    /** Takes the button at [position], if there is one. */
    fun start(position: Offset): Boolean {
        val index = cells.indexOfFirst { it.contains(position.round()) }
        val taken = order.getOrNull(index) ?: return false
        grip = position - cells[index].topLeft.toOffset()
        at = cells[index].topLeft
        finger = null
        top = taken
        button = taken
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        return true
    }

    fun moveTo(finger: Offset) {
        val from = order.indexOf(button)
        val cell = cells.getOrNull(from) ?: return
        this.finger = finger
        val corner = (finger - grip).round()
        // It does not leave the grid.
        at = IntOffset(
            corner.x.coerceIn(0, (cells.maxOf { it.right } - cell.width).coerceAtLeast(0)),
            corner.y.coerceIn(0, (cells.last().bottom - cell.height).coerceAtLeast(0)),
        )
        val to = cellAt(cells, at + IntOffset(cell.width / 2, cell.height / 2)) ?: return
        if (to == from) return
        order = order.moved(from, to)
        change(order)
        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
    }

    /** It goes to its cell from where it was let go. */
    fun end() {
        button?.let { places[it] = Animatable(at, IntOffset.VectorConverter) }
        button = null
    }

    /** How far the panel is to be scrolled in this frame: the nearer the finger to its edge, the faster. */
    fun pull(scroll: ScrollState): Float {
        val y = (finger ?: return 0f).y - scroll.value
        val edge = scroll.viewportSize * EDGE
        if (edge <= 0f) return 0f
        val over = if (y < edge) y - edge else (y - scroll.viewportSize + edge).coerceAtLeast(0f)
        return (over / edge).coerceIn(-1f, 1f) * edge * PER_FRAME
    }

    /** The grid went by under the finger: the button stays with the finger. */
    fun scrolled(by: Float) {
        val before = finger
        if (by != 0f && before != null) moveTo(before + Offset(0f, by))
    }

    private companion object {
        const val EDGE = 0.18f
        const val PER_FRAME = 0.12f
    }
}
