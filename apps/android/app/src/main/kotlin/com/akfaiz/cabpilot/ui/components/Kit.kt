package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.progressSemantics
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import kotlin.math.roundToInt

/*
 * The app's own components, drawn on Compose's foundation alone: a card, words, buttons, a field, a switch, a choice, a
 * dropdown, a question and the signs of waiting. Every screen is made of these, so a button on the map and one in Settings are the
 * same button. Everything that is pressed is at least 48 dp, and more on the map.
 */

/** The color of words that name none of their own: the ink of the surface they lie on. */
private val LocalInk = compositionLocalOf { Color.Unspecified }

private val ShadowColor = Color(0xFF0B1B28)
private const val DISABLED = 0.42f

/** Words, in one of [CabType]'s sizes. */
@Composable
fun Text(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = CabType.body,
    color: Color = Color.Unspecified,
    textAlign: TextAlign = TextAlign.Unspecified,
    maxLines: Int = Int.MAX_VALUE,
    softWrap: Boolean = true,
    overflow: TextOverflow = TextOverflow.Clip,
) {
    val ink = when {
        color.isSpecified -> color
        style.color.isSpecified -> style.color
        LocalInk.current.isSpecified -> LocalInk.current
        else -> Cab.colors.ink
    }
    BasicText(text, modifier, style = style.copy(color = ink, textAlign = textAlign), overflow = overflow, softWrap = softWrap, maxLines = maxLines)
}

/** The face of a card or a button: its color and corners, a soft shadow under it and a thin line around it. */
fun Modifier.face(shape: Shape, color: Color, edge: Color = Color.Transparent, elevation: Dp = 0.dp): Modifier =
    shadow(elevation, shape, clip = false, ambientColor = ShadowColor, spotColor = ShadowColor)
        .clip(shape)
        .background(color)
        .border(1.dp, edge, shape)

/** A card. What is under it (the map) takes no touch through it. */
@Composable
fun Panel(
    modifier: Modifier = Modifier,
    shape: Shape = CabShapes.card,
    color: Color = Cab.colors.card,
    elevation: Dp = 0.dp,
    content: @Composable BoxScope.() -> Unit,
) {
    CompositionLocalProvider(LocalInk provides Cab.colors.ink) {
        Box(modifier.face(shape, color, Cab.colors.edge, elevation).pointerInput(Unit) {}, propagateMinConstraints = true, content = content)
    }
}

/** [PRIMARY] is the one thing a screen asks for, [QUIET] the others, [DANGER] what takes something away. */
enum class ActionKind { PRIMARY, QUIET, DANGER }

/** A button with words, and a picture before them if it has one. [elevated] is for one that floats over the map. */
@Composable
fun ActionButton(
    words: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ActionKind = ActionKind.PRIMARY,
    enabled: Boolean = true,
    elevated: Boolean = false,
    /** Less room around the words, where two buttons share a narrow card. */
    snug: Boolean = false,
    glyph: (@Composable (Color) -> Unit)? = null,
) {
    val colors = Cab.colors
    val container = when (kind) {
        ActionKind.PRIMARY -> colors.accent
        ActionKind.QUIET -> colors.soft
        ActionKind.DANGER -> colors.dangerSoft
    }
    val ink = when (kind) {
        ActionKind.PRIMARY -> colors.onAccent
        ActionKind.QUIET -> colors.ink
        ActionKind.DANGER -> colors.danger
    }
    Row(
        modifier
            .alpha(if (enabled) 1f else DISABLED)
            .face(CabShapes.button, container, elevation = if (elevated) OverlayElevation else 0.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 52.dp)
            .padding(horizontal = if (snug) 8.dp else 18.dp, vertical = if (snug) 4.dp else 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
    ) {
        glyph?.invoke(ink)
        Text(words, style = CabType.label, color = ink, textAlign = TextAlign.Center)
    }
}

/** A picture that is pressed, inside a card or a field. [description] is what a screen reader says. */
@Composable
fun GlyphButton(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    color: Color = Cab.colors.ink,
    glyph: @Composable (Color) -> Unit,
) {
    Box(
        modifier
            .size(48.dp)
            .clip(CabShapes.button)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .alpha(if (enabled) 1f else DISABLED),
        contentAlignment = Alignment.Center,
    ) { glyph(color) }
}

/** A line to type in: its [label] stands over what is typed, and its edge turns teal while it is being typed in. */
@Composable
fun Field(
    state: TextFieldState,
    label: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    hint: String? = null,
    limit: InputTransformation? = null,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    onKeyboardAction: KeyboardActionHandler? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = Cab.colors
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    val edge by animateColorAsState(if (focused) colors.accent else colors.line, tween(150), label = "fieldEdge")
    Column(modifier.alpha(if (enabled) 1f else DISABLED), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            Modifier.fillMaxWidth().clip(CabShapes.button).background(colors.soft).border(if (focused) 2.dp else 1.dp, edge, CabShapes.button),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicTextField(
                state = state,
                enabled = enabled,
                inputTransformation = limit,
                lineLimits = TextFieldLineLimits.SingleLine,
                textStyle = CabType.body.copy(color = colors.ink),
                cursorBrush = SolidColor(colors.accent),
                interactionSource = interactions,
                keyboardOptions = keyboardOptions,
                onKeyboardAction = onKeyboardAction,
                // The label is read out with the field it belongs to.
                modifier = Modifier.weight(1f).semantics(mergeDescendants = true) {},
                decorator = { input ->
                    // Empty and at rest, the label stands where the words will; it moves up to make room for them.
                    val atRest = state.text.isEmpty() && !focused
                    Box(Modifier.heightIn(min = 60.dp).padding(horizontal = 16.dp, vertical = 8.dp), contentAlignment = Alignment.CenterStart) {
                        if (atRest) Text(label, color = colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Column {
                            if (!atRest) Text(label, style = CabType.caption, color = if (focused) colors.accent else colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            input()
                        }
                    }
                },
            )
            trailing?.invoke()
        }
        if (hint != null) Text(hint, style = CabType.note, color = colors.inkQuiet, modifier = Modifier.padding(horizontal = 16.dp))
    }
}

/** A setting that is on or off: the whole row is what is pressed. */
@Composable
fun SwitchRow(title: String, note: String?, checked: Boolean, onChange: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().toggleable(checked, role = Role.Switch, onValueChange = onChange).heightIn(min = 64.dp).padding(horizontal = 18.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = CabType.heading)
            if (note != null) Text(note, style = CabType.note, color = Cab.colors.inkQuiet)
        }
        SwitchFace(checked)
    }
}

/** A row that leads to a page of its own. */
@Composable
fun LinkRow(title: String, note: String?, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 64.dp).padding(horizontal = 18.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = CabType.heading)
            if (note != null) Text(note, style = CabType.note, color = Cab.colors.inkQuiet)
        }
        NextGlyph(Cab.colors.inkQuiet)
    }
}

/** A road lane with a marker that slides along it: teal when on. */
@Composable
private fun SwitchFace(on: Boolean) {
    val colors = Cab.colors
    val at by animateFloatAsState(if (on) 1f else 0f, tween(180), label = "switchAt")
    val track by animateColorAsState(if (on) colors.accent else colors.soft, tween(180), label = "switchTrack")
    val edge by animateColorAsState(if (on) colors.accent else colors.inkQuiet, tween(180), label = "switchEdge")
    val knob by animateColorAsState(if (on) colors.onAccent else colors.inkQuiet, tween(180), label = "switchKnob")
    Canvas(Modifier.size(52.dp, 30.dp)) {
        val round = CornerRadius(size.height * 0.36f)
        val line = 1.5.dp.toPx()
        drawRoundRect(track, cornerRadius = round)
        drawRoundRect(edge, topLeft = Offset(line / 2, line / 2), size = Size(size.width - line, size.height - line), cornerRadius = round, style = Stroke(line))
        val gap = 6.dp.toPx()
        val side = size.height - gap * 2
        drawRoundRect(knob, topLeft = Offset(gap + (size.width - side - gap * 2) * at, gap), size = Size(side, side), cornerRadius = CornerRadius(side * 0.32f))
    }
}

/** A few short choices side by side, one of them on; none while [selected] is null. */
@Composable
fun <T> Segments(options: List<T>, selected: T?, onSelect: (T) -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, words: @Composable (T) -> String) {
    val colors = Cab.colors
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val labels = options.map { words(it) }
    BoxWithConstraints(modifier.fillMaxWidth().alpha(if (enabled) 1f else DISABLED).clip(CabShapes.button).background(colors.soft).padding(4.dp).selectableGroup()) {
        // Side by side while every word fits in its share; where one would break in two, under each other.
        val share = (maxWidth - 4.dp * (options.size - 1)) / options.size - 16.dp
        val fits = labels.all { label -> label.split(' ').all { with(density) { measurer.measure(it, CabType.label, softWrap = false).size.width.toDp() } <= share } }
        val segment: @Composable (Int, Modifier) -> Unit = { index, segmentModifier ->
            val on = options[index] == selected
            val container by animateColorAsState(if (on) colors.accent else Color.Transparent, tween(160), label = "segment")
            Box(
                segmentModifier.heightIn(min = 48.dp).clip(CabShapes.inner).background(container)
                    .selectable(selected = on, enabled = enabled, role = Role.RadioButton, onClick = { onSelect(options[index]) }).padding(horizontal = 8.dp, vertical = 6.dp),
                contentAlignment = Alignment.Center,
            ) { Text(labels[index], style = CabType.label, color = if (on) colors.onAccent else colors.ink, textAlign = TextAlign.Center) }
        }
        if (fits) {
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (index in options.indices) segment(index, Modifier.weight(1f).fillMaxHeight())
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) { for (index in options.indices) segment(index, Modifier.fillMaxWidth()) }
        }
    }
}

private val SliderKnob = 26.dp

/** A setting that is more or less of something: a marker to drag along a track, or to send to where it is pressed. The track is lit between it and [default]. */
@Composable
fun <T> SliderRow(title: String, note: String?, steps: List<T>, selected: T, default: T, onSelect: (T) -> Unit, modifier: Modifier = Modifier, words: @Composable (T) -> String) {
    val colors = Cab.colors
    val at = steps.indexOf(selected).coerceAtLeast(0)
    val last = steps.size - 1
    val value = words(steps[at])
    val shown = animateFloatAsState(at.toFloat() / last, tween(120), label = "sliderAt")
    val select by rememberUpdatedState { index: Int -> if (steps[index] != selected) onSelect(steps[index]) }
    val pick: PointerInputScope.(Float) -> Unit = { x ->
        val side = SliderKnob.toPx() / 2
        select(((x - side) / (size.width - side * 2) * last).roundToInt().coerceIn(0, last))
    }
    Column(modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        // The slider itself says all of it to a screen reader, but for the note.
        Row(Modifier.clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(title, Modifier.weight(1f), style = CabType.heading)
            Text(value, style = CabType.heading, color = colors.accent, maxLines = 1, softWrap = false)
        }
        if (note != null) Text(note, style = CabType.note, color = colors.inkQuiet)
        Canvas(
            Modifier.fillMaxWidth().height(48.dp)
                .semantics {
                    contentDescription = title
                    stateDescription = value
                    progressBarRangeInfo = ProgressBarRangeInfo(at.toFloat(), 0f..last.toFloat(), last - 1)
                    setProgress { wanted -> select(wanted.roundToInt().coerceIn(0, last)); true }
                }
                // Each has its own: the two started together in one would miss the first touch.
                .pointerInput(last) { detectTapGestures { pick(it.x) } }
                // Only along the track: a finger that goes up or down scrolls the page.
                .pointerInput(last) { detectHorizontalDragGestures(onDragStart = { pick(it.x) }) { change, _ -> change.consume(); pick(change.position.x) } },
        ) {
            val knob = SliderKnob.toPx()
            val y = size.height / 2
            fun x(share: Float) = knob / 2 + (size.width - knob) * share
            val middle = x(steps.indexOf(default).coerceAtLeast(0).toFloat() / last)
            val line = 6.dp.toPx()
            drawLine(colors.line, Offset(x(0f), y), Offset(x(1f), y), line, StrokeCap.Round)
            drawLine(colors.accent, Offset(middle, y), Offset(x(shown.value), y), line, StrokeCap.Round)
            drawLine(colors.inkQuiet, Offset(middle, y - knob * 0.42f), Offset(middle, y + knob * 0.42f), 2.dp.toPx(), StrokeCap.Round)
            val corner = Offset(x(shown.value) - knob / 2, y - knob / 2)
            drawRoundRect(colors.accent, corner, Size(knob, knob), CornerRadius(knob * 0.34f))
            drawRoundRect(colors.onAccent, corner + Offset(knob, knob) * 0.34f, Size(knob, knob) * 0.32f, CornerRadius(knob * 0.1f))
        }
    }
}

/** One of a list of choices, ticked when it is the one. */
@Composable
fun ChoiceRow(words: String, selected: Boolean, onSelect: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().selectable(selected = selected, role = Role.RadioButton, onClick = onSelect).heightIn(min = 54.dp).padding(horizontal = 18.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(words, style = CabType.heading, color = if (selected) Cab.colors.accent else Cab.colors.ink, modifier = Modifier.weight(1f))
        if (selected) CheckGlyph(Cab.colors.accent) else Box(Modifier.size(24.dp))
    }
}

/** How tall an open list gets before it scrolls: five rows and a half, so that it shows there is more. */
private val MenuHeight = 300.dp

/**
 * One choice out of a list that may grow long: a row that says of what and which, and opens the list over the page. For a few short
 * choices that are all worth seeing there is [Segments].
 */
@Composable
fun <T> DropdownRow(title: String, options: List<T>, selected: T, onSelect: (T) -> Unit, modifier: Modifier = Modifier, words: @Composable (T) -> String) {
    var open by remember { mutableStateOf(false) }
    val turn = animateFloatAsState(if (open) 180f else 0f, tween(160), label = "dropdownTurn")
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val width = maxWidth
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.DropdownList) { open = true }.heightIn(min = 64.dp).padding(horizontal = 18.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween, itemVerticalAlignment = Alignment.CenterVertically) {
                Text(title, style = CabType.heading, modifier = Modifier.padding(end = 16.dp))
                Text(words(selected), color = Cab.colors.inkQuiet)
            }
            ChevronGlyph(Cab.colors.inkQuiet, Modifier.graphicsLayer { rotationZ = turn.value })
        }
        if (open) {
            Popup(popupPositionProvider = UnderOrOver, onDismissRequest = { open = false }, properties = PopupProperties(focusable = true)) {
                // The room around the card is where its shadow falls, and keeps it off the row it came from.
                Panel(Modifier.padding(8.dp).width(width), elevation = 8.dp) {
                    Column(Modifier.heightIn(max = MenuHeight).verticalScroll(rememberScrollState()).selectableGroup()) {
                        for ((index, option) in options.withIndex()) {
                            if (index > 0) RowLine()
                            ChoiceRow(words(option), option == selected, {
                                open = false
                                if (option != selected) onSelect(option)
                            })
                        }
                    }
                }
            }
        }
    }
}

/** Under what opened it; over it where there is no room under; and inside the window where there is room for neither. */
private object UnderOrOver : PopupPositionProvider {
    override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
        val x = anchorBounds.left - (popupContentSize.width - anchorBounds.width) / 2
        val y = when {
            anchorBounds.bottom + popupContentSize.height <= windowSize.height -> anchorBounds.bottom
            anchorBounds.top >= popupContentSize.height -> anchorBounds.top - popupContentSize.height
            else -> (windowSize.height - popupContentSize.height).coerceAtLeast(0)
        }
        return IntOffset(x, y)
    }
}

/** A point downwards: there is more to choose from here. */
@Composable
private fun ChevronGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(24.dp)) {
        val w = size.width
        val h = size.height
        val line = 2.5.dp.toPx()
        drawLine(color, Offset(w * 0.24f, h * 0.38f), Offset(w * 0.5f, h * 0.64f), strokeWidth = line, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.5f, h * 0.64f), Offset(w * 0.76f, h * 0.38f), strokeWidth = line, cap = StrokeCap.Round)
    }
}

/** A thin line between two rows. */
@Composable
fun RowLine(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(1.dp).background(Cab.colors.line))
}

/** A question that takes something away: it stands over the screen until it is answered. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Question(title: String, body: String, confirm: String, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    Dialog(onDismissRequest = onDismiss) {
        Panel(Modifier.widthIn(max = 440.dp), elevation = 16.dp) {
            Column(Modifier.padding(24.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(title, style = CabType.title)
                Text(body, color = Cab.colors.inkQuiet)
                FlowRow(
                    Modifier.fillMaxWidth().padding(top = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    ActionButton(stringResource(R.string.action_cancel), onDismiss, kind = ActionKind.QUIET)
                    ActionButton(confirm, onConfirm, kind = ActionKind.DANGER)
                }
            }
        }
    }
}

private val BarHeight = 8.dp

/** How far something has come, 0 to 1; a [mark] stands across it at a share that matters. */
@Composable
fun ProgressBar(progress: () -> Float, modifier: Modifier = Modifier, color: Color = Cab.colors.accent, mark: Float? = null) {
    val track = Cab.colors.soft
    val ink = Cab.colors.ink
    Canvas(modifier.fillMaxWidth().height(BarHeight).progressSemantics(progress().coerceIn(0f, 1f))) {
        val round = CornerRadius(size.height / 2)
        drawRoundRect(track, cornerRadius = round)
        val done = size.width * progress().coerceIn(0f, 1f)
        if (done > 0f) drawRoundRect(color, size = Size(maxOf(done, size.height), size.height), cornerRadius = round)
        if (mark != null) {
            val at = size.width * mark.coerceIn(0f, 1f)
            drawLine(ink, Offset(at, 0f), Offset(at, size.height), strokeWidth = 2.dp.toPx())
        }
    }
}

/** Something is being waited for, for as long as it takes: a stretch of teal that travels along the track. */
@Composable
fun BusyBar(modifier: Modifier = Modifier) {
    val track = Cab.colors.soft
    val fill = Cab.colors.accent
    val travel = rememberInfiniteTransition(label = "busyBar")
    val at by travel.animateFloat(0f, 1f, infiniteRepeatable(tween(1300, easing = FastOutSlowInEasing)), label = "busyBarAt")
    Canvas(modifier.fillMaxWidth().height(BarHeight).clip(CabShapes.pill).progressSemantics()) {
        drawRect(track)
        val length = size.width * 0.35f
        drawRoundRect(fill, topLeft = Offset((size.width + length) * at - length, 0f), size = Size(length, size.height), cornerRadius = CornerRadius(size.height / 2))
    }
}

/** The same beside a line of words: a turning ring. */
@Composable
fun BusyRing(modifier: Modifier = Modifier) {
    val track = Cab.colors.line
    val fill = Cab.colors.accent
    val turning = rememberInfiniteTransition(label = "busyRing")
    val degrees by turning.animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), label = "busyRingAt")
    Canvas(modifier.size(28.dp).progressSemantics()) {
        val line = 3.5.dp.toPx()
        val box = Size(size.width - line, size.height - line)
        drawArc(track, 0f, 360f, useCenter = false, topLeft = Offset(line / 2, line / 2), size = box, style = Stroke(line))
        drawArc(fill, degrees, 90f, useCenter = false, topLeft = Offset(line / 2, line / 2), size = box, style = Stroke(line, cap = StrokeCap.Round))
    }
}
