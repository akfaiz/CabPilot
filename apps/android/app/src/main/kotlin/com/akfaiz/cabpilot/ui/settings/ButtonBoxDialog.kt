package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.zIndex
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ButtonGroup
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.AddGlyph
import com.akfaiz.cabpilot.ui.components.BoxButtonGlyph
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.DownGlyph
import com.akfaiz.cabpilot.ui.components.DragGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.UpGlyph
import com.akfaiz.cabpilot.ui.components.boxButtonName
import com.akfaiz.cabpilot.ui.components.buttonGroupName
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import kotlin.math.abs

/** The same list with the button at [from] put at [to]. */
private fun List<BoxButton>.moved(from: Int, to: Int): List<BoxButton> = toMutableList().apply { add(to, removeAt(from)) }

/**
 * Which buttons the button box shows and in what order: those shown are first, to be dragged into place, and the others
 * under them by what they belong to. Everything acts at once, so there is nothing to save or to take back.
 */
@Composable
internal fun ButtonBoxDialog(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit, onDismiss: () -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BoxWithConstraints(Modifier.padding(16.dp)) {
            val large = LocalDensity.current.fontScale
            // On a phone on its side the buttons stand by the title, to leave the height to the list.
            val short = maxHeight < 420.dp && maxWidth > 480.dp * large
            // A narrow one has no room for the arrows too: there the handle does it alone.
            val arrows = maxWidth >= 420.dp * large
            Panel(Modifier.widthIn(max = if (short) 640.dp else 480.dp), elevation = 16.dp) {
                Column {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = if (short) 8.dp else 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(stringResource(R.string.settings_button_box), Modifier.weight(1f), style = CabType.title)
                        if (short) Buttons(shown, onChange, onDismiss)
                    }
                    RowLine()
                    val scroll = rememberScrollState()
                    val drag = remember { Drag() }
                    SideEffect { drag.follow(shown, onChange) }
                    // Held near the edge of the list, a button takes the list along.
                    LaunchedEffect(drag.button) { while (drag.button != null) withFrameNanos { drag.scrolled(scroll.dispatchRawDelta(drag.pull)) } }
                    Column(Modifier.weight(1f, fill = false).onGloballyPositioned { drag.window = it.boundsInRoot() }.verticalScroll(scroll)) {
                        SectionTitle(stringResource(R.string.settings_button_box_shown), Modifier.padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 4.dp))
                        if (shown.isEmpty()) Text(stringResource(R.string.button_box_empty), Modifier.padding(horizontal = 18.dp, vertical = 14.dp), color = Cab.colors.inkQuiet)
                        for ((index, button) in shown.withIndex()) {
                            key(button) { ShownRow(button, index, shown, drag, arrows, onChange) }
                        }
                        for (group in ButtonGroup.entries) {
                            val others = BoxButton.entries.filter { it.group == group && it !in shown }
                            if (others.isEmpty()) continue
                            SectionTitle(stringResource(buttonGroupName(group)), Modifier.padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 4.dp))
                            for (button in others) {
                                val name = stringResource(boxButtonName(button))
                                ButtonRow(button, name) {
                                    GlyphButton(stringResource(R.string.settings_button_box_add, name), { onChange(shown + button) }, color = Cab.colors.accent) { AddGlyph(it) }
                                }
                            }
                        }
                        RowLine()
                        Text(
                            stringResource(R.string.settings_button_box_note), Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
                            style = CabType.note, color = Cab.colors.inkQuiet,
                        )
                    }
                    if (!short) {
                        RowLine()
                        FlowRow(
                            Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) { Buttons(shown, onChange, onDismiss) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Buttons(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit, onDismiss: () -> Unit) {
    ActionButton(stringResource(R.string.settings_widgets_defaults), { onChange(BoxButton.Defaults) }, kind = ActionKind.QUIET, enabled = shown != BoxButton.Defaults)
    ActionButton(stringResource(R.string.action_done), onDismiss)
}

/** The picture and the name of a button, and what can be done with it. */
@Composable
private fun ButtonRow(button: BoxButton, name: String, modifier: Modifier = Modifier, handle: (@Composable () -> Unit)? = null, actions: @Composable () -> Unit) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = if (handle == null) 18.dp else 6.dp, end = 10.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        handle?.invoke()
        // As wide as the widest picture, so the names stand under each other.
        Box(Modifier.width(44.dp), contentAlignment = Alignment.Center) { BoxButtonGlyph(button, Cab.colors.inkQuiet, 22.dp) }
        Text(name, Modifier.weight(1f).padding(horizontal = 10.dp), style = CabType.label)
        actions()
    }
}

/** A button that is shown: its handle drags it up and down the list. For a screen reader the handle has the two moves as actions. */
@Composable
private fun ShownRow(button: BoxButton, index: Int, shown: List<BoxButton>, drag: Drag, arrows: Boolean, onChange: (List<BoxButton>) -> Unit) {
    val name = stringResource(boxButtonName(button))
    val up = stringResource(R.string.settings_button_box_up, name)
    val down = stringResource(R.string.settings_button_box_down, name)
    val toMove = stringResource(R.string.settings_button_box_move, name)
    val dragged = drag.button == button
    val moveUp = { onChange(shown.moved(index, index - 1)) }
    val moveDown = { onChange(shown.moved(index, index + 1)) }
    ButtonRow(
        button, name,
        Modifier.onSizeChanged { drag.heights[button] = it.height }
            .zIndex(if (dragged) 1f else 0f)
            .graphicsLayer { translationY = if (drag.button == button) drag.offset else 0f }
            .then(if (dragged) Modifier.background(Cab.colors.soft) else Modifier),
        handle = {
            val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
            Box(
                Modifier.size(48.dp)
                    .semantics {
                        contentDescription = toMove
                        customActions = listOfNotNull(
                            if (index > 0) CustomAccessibilityAction(up) { moveUp(); true } else null,
                            if (index < shown.lastIndex) CustomAccessibilityAction(down) { moveDown(); true } else null,
                        )
                    }
                    .onGloballyPositioned { place[0] = it }
                    .pointerInput(button) {
                        detectVerticalDragGestures(onDragStart = { drag.start(button) }, onDragEnd = drag::end, onDragCancel = drag::end) { change, by ->
                            change.consume()
                            place[0]?.takeIf { it.isAttached }?.let { drag.finger = it.localToRoot(change.position).y }
                            drag.moved(by)
                        }
                    },
                contentAlignment = Alignment.Center,
            ) { DragGlyph(Cab.colors.inkQuiet) }
        },
    ) {
        if (arrows) {
            GlyphButton(up, moveUp, enabled = index > 0) { UpGlyph(it) }
            GlyphButton(down, moveDown, enabled = index < shown.lastIndex) { DownGlyph(it) }
        }
        GlyphButton(stringResource(R.string.settings_button_box_remove, name), { onChange(shown - button) }, color = Cab.colors.inkQuiet) { CloseGlyph(it) }
    }
}

/** A button being dragged along the list. It changes places with its neighbor once it is half over it. */
private class Drag {
    var button by mutableStateOf<BoxButton?>(null)
        private set

    /** How far the button is drawn from its place in the list, in pixels. */
    var offset by mutableFloatStateOf(0f)
        private set
    val heights = mutableStateMapOf<BoxButton, Int>()

    /** Where the list is seen and where the finger is, in the window. */
    var window = Rect.Zero
    var finger = Float.NaN

    private var order: List<BoxButton> = emptyList()
    private var change: (List<BoxButton>) -> Unit = {}

    /** How far the list is to be scrolled in this frame: the nearer to its edge, the faster. */
    val pull: Float
        get() {
            if (finger.isNaN()) return 0f
            val edge = window.height * EDGE
            val over = if (finger < window.top + edge) finger - window.top - edge else if (finger > window.bottom - edge) finger - window.bottom + edge else 0f
            return (over / edge).coerceIn(-1f, 1f) * edge * PER_FRAME
        }

    fun follow(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit) {
        // While dragging, the order here is ahead of the one that is kept until that has come round.
        if (button == null) order = shown
        change = onChange
    }

    fun start(dragged: BoxButton) {
        button = dragged
        offset = 0f
        finger = Float.NaN
    }

    fun end() {
        button = null
        offset = 0f
    }

    fun moved(by: Float) {
        val dragged = button ?: return
        offset += by
        while (true) {
            val at = order.indexOf(dragged)
            val to = if (offset > 0) at + 1 else at - 1
            val height = order.getOrNull(to)?.let { heights[it] } ?: return
            if (height == 0 || abs(offset) <= height / 2f) return
            offset -= if (to > at) height else -height
            order = order.moved(at, to)
            change(order)
        }
    }

    /** The list went by under the finger: the button stays with the finger. */
    fun scrolled(by: Float) {
        if (by != 0f) moved(by)
    }

    private companion object {
        const val EDGE = 0.15f
        const val PER_FRAME = 0.15f
    }
}
