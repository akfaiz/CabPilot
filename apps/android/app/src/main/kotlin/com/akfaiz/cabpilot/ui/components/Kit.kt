package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType

/*
 * The app's own components, drawn on Compose's foundation alone: a card, words, buttons, a field, a switch, a choice, a
 * dropdown, a question and the signs of waiting. Every screen is made of these, so a button on the map and one in Settings are the
 * same button. Everything that is pressed is at least 48 dp, and more on the map.
 */

/** The color of words that name none of their own: the ink of the surface they lie on. */
internal val LocalInk = compositionLocalOf { Color.Unspecified }

private val ShadowColor = Color(0xFF0B1B28)

internal const val DISABLED = 0.42f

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

/** A card, with the edge of the look around it. What is under it (the map) takes no touch through it. */
@Composable
fun Panel(
    modifier: Modifier = Modifier,
    shape: Shape = CabShapes.card,
    color: Color = Cab.colors.card,
    elevation: Dp = 0.dp,
    content: @Composable BoxScope.() -> Unit,
) {
    CompositionLocalProvider(LocalInk provides Cab.colors.ink) {
        Box(modifier.cardFace(shape, color, elevation).pointerInput(Unit) {}, propagateMinConstraints = true, content = content)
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
