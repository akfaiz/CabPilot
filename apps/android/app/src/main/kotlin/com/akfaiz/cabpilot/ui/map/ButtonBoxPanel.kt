package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ControlsState
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.presentation.ButtonLight
import com.akfaiz.cabpilot.ui.components.AddGlyph
import com.akfaiz.cabpilot.ui.components.BackGlyph
import com.akfaiz.cabpilot.ui.components.ButtonFace
import com.akfaiz.cabpilot.ui.components.ButtonGrid
import com.akfaiz.cabpilot.ui.components.CheckGlyph
import com.akfaiz.cabpilot.ui.components.EditGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.HudMaxFontScale
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.boxButtonName
import com.akfaiz.cabpilot.ui.components.face
import com.akfaiz.cabpilot.ui.settings.AddButtonsDialog
import com.akfaiz.cabpilot.ui.settings.ButtonGridEditor
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The room the title takes at the usual text size. */
private val TitleWidth = 92.dp

/** How long a finger rests on a panel that scrolls before it is a press and not the start of a drag. */
private const val PRESS_AFTER_MS = 70L

/** How long a screen reader's tap holds the button. */
private const val TAP_MS = 80L

/**
 * The button box: the driver's choice of the game's [buttons], in their order. A finger on one holds it down in the game
 * ([onButton] with true) until it is lifted, so the horn sounds for as long; more than one can be held. A button whose
 * switch the game tells of has a light, on or off. While the PC cannot press buttons the panel says why, and they are dimmed.
 * The driver puts them in order here, where they stand, and adds others from a list; [onChange] has the new choice.
 */
@Composable
fun ButtonBoxPanel(
    buttons: List<BoxButton>,
    live: LiveState,
    onButton: (BoxButton, Boolean) -> Unit,
    onChange: (List<BoxButton>) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var ordering by rememberSaveable { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(if (ordering) R.string.button_box_order else R.string.button_box_title)
    val obstacle = obstacle(live)
    val back = { if (ordering) ordering = false else onDismiss() }
    BackHandler(onBack = back)
    Panel(modifier.semantics { paneTitle = title }, elevation = OverlayElevation) {
        Column {
            BoxWithConstraints {
                // On the dashboard the panel can be too narrow for its title, which is better left out than cut off.
                val titled = maxWidth >= (if (ordering) 116.dp else 164.dp) + TitleWidth * minOf(LocalDensity.current.fontScale, HudMaxFontScale)
                Row(Modifier.padding(horizontal = 6.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    GlyphButton(stringResource(if (ordering) R.string.action_back else R.string.button_box_close), back) { BackGlyph(it) }
                    if (titled) HudScale { Text(title, Modifier.weight(1f).padding(horizontal = 4.dp).semantics { heading() }, style = CabType.heading, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    else Spacer(Modifier.weight(1f))
                    if (ordering) {
                        GlyphButton(stringResource(R.string.action_done), { ordering = false }, color = Cab.colors.accent) { CheckGlyph(it) }
                    } else {
                        GlyphButton(stringResource(R.string.button_box_add), { adding = true }) { AddGlyph(it) }
                        GlyphButton(stringResource(R.string.button_box_order), { ordering = true }) { EditGlyph(it) }
                    }
                }
            }
            if (ordering) {
                ButtonGridEditor(buttons, onChange, Modifier.weight(1f, fill = false))
            } else {
                if (obstacle != null) Text(stringResource(obstacle), Modifier.padding(start = 16.dp, end = 16.dp, bottom = 10.dp), style = CabType.note, color = Cab.colors.inkQuiet)
                if (buttons.isEmpty()) Text(stringResource(R.string.button_box_empty), Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp), color = Cab.colors.inkQuiet)
                val scroll = rememberScrollState()
                ButtonGrid(buttons, Modifier.weight(1f, fill = false).verticalScroll(scroll).padding(start = 10.dp, end = 10.dp, bottom = 10.dp)) { button ->
                    PanelButton(button, ButtonLight.of(button, live.snapshot), enabled = obstacle == null, scroll, onButton)
                }
            }
        }
    }
    if (adding) AddButtonsDialog(buttons, onChange, onDismiss = { adding = false })
}

/** Why the buttons do nothing now; null while they work. */
@StringRes
private fun obstacle(live: LiveState): Int? = when {
    live.link != LinkState.CONNECTED || live.networkBlocked -> R.string.button_box_disconnected
    else -> when (live.connection.controls) {
        // What is pressed while nothing comes back would be done late, or not at all.
        ControlsState.READY -> if (live.isFresh) null else R.string.button_box_inactive
        ControlsState.OFF -> R.string.button_box_off
        ControlsState.NO_GAME -> R.string.button_box_no_game
        ControlsState.PLUGIN_OUTDATED -> R.string.button_box_plugin_outdated
        ControlsState.INACTIVE -> R.string.button_box_inactive
        ControlsState.UNKNOWN -> R.string.button_box_unavailable
        // Told right after the connection by a PC that has the buttons.
        null -> R.string.button_box_old_pc
    }
}

/** One button: its picture and name, and its [light] in the corner. */
@Composable
private fun PanelButton(button: BoxButton, light: ButtonLight?, enabled: Boolean, scroll: ScrollState, onButton: (BoxButton, Boolean) -> Unit) {
    val colors = Cab.colors
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val send by rememberUpdatedState(onButton)
    var down by remember { mutableStateOf(false) }
    val on = light?.on == true
    val container by animateColorAsState(if (down) colors.accent else if (on) colors.accentSoft else colors.soft, tween(if (down) 0 else 160), label = "boxButton")
    val ink = if (down) colors.onAccent else if (on) colors.onAccentSoft else colors.ink
    val name = stringResource(boxButtonName(button))
    val state = light?.let { stringResource(if (it.on) R.string.button_on else R.string.button_off) }
    val step = light?.step?.let { stringResource(R.string.button_step, it) }
    Box(
        Modifier
            .alpha(if (enabled) 1f else 0.42f)
            .clearAndSetSemantics {
                role = Role.Button
                contentDescription = name
                if (state != null) stateDescription = step ?: state
                if (!enabled) disabled()
                onClick {
                    if (enabled) scope.launch {
                        send(button, true)
                        try {
                            delay(TAP_MS)
                        } finally {
                            send(button, false)
                        }
                    }
                    enabled
                }
            }
            .face(CabShapes.button, container)
            // Leaving the panel, or losing the PC, lets go as lifting the finger does.
            .pointerInput(button, enabled) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val first = awaitFirstDown()
                    var lifted = false
                    if (scroll.maxValue > 0) {
                        // The panel scrolls: a finger that sets off at once is dragging it, and one that is gone at once was a tap.
                        val early = try {
                            withTimeout(PRESS_AFTER_MS) { waitForUpOrCancellation() ?: return@withTimeout false }
                        } catch (_: PointerEventTimeoutCancellationException) {
                            null
                        }
                        if (early == false) return@awaitEachGesture
                        lifted = early != null
                    }
                    down = true
                    haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
                    send(button, true)
                    try {
                        while (!lifted) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == first.id }
                            lifted = change == null || change.changedToUp() || !change.pressed
                            // Held, it stays held wherever the finger goes: the panel does not scroll away under it.
                            change?.consume()
                        }
                    } finally {
                        down = false
                        send(button, false)
                    }
                }
            },
    ) {
        ButtonFace(button, ink, Modifier.align(Alignment.Center))
        if (light != null) {
            val corner = Modifier.align(Alignment.TopEnd).padding(7.dp)
            // Lit, it is filled; dark, only a ring: the color is not all that tells them apart.
            if (light.step != null) Text(light.step.toString(), corner, style = CabType.caption, color = if (down) ink else colors.accent)
            else Box(corner.size(9.dp).then(if (on) Modifier.background(if (down) ink else colors.accent, CircleShape) else Modifier.border(1.5.dp, if (down) ink else colors.inkQuiet, CircleShape)))
        }
    }
}
