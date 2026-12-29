package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.ui.components.ButtonBoxGlyph
import com.akfaiz.cabpilot.ui.components.CompassGlyph
import com.akfaiz.cabpilot.ui.components.GameClock
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.OverlayButton
import com.akfaiz.cabpilot.ui.components.RecenterGlyph
import com.akfaiz.cabpilot.ui.components.SearchGlyph
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.StatusChip
import com.akfaiz.cabpilot.ui.components.VoiceGlyph
import com.akfaiz.cabpilot.ui.components.settingsWords
import com.akfaiz.cabpilot.ui.statusLabel

/** The state of the connection. */
@Composable
internal fun StateChip(hud: Hud) {
    // The color for the card it stands on, which is black in the classic layout also by day.
    val (_, color) = statusLabel(hud.drive.live)
    val pill: @Composable () -> Unit = { StatusChip(hud.drive.status, color, pulsing = hud.drive.live.isTrying) }
    // Over small buttons the pill has less width: a word larger than the cards' would break in two.
    if (hud.room.small) HudScale(content = pill) else pill()
}

/** The time of day in the game. */
@Composable
internal fun Clock(hud: Hud, fit: HudFit) {
    val minute = Display.gameMinuteOfDay(hud.drive.snapshot?.gameTimeMinutes, 0).takeIf { hud.drive.readings.shows(TelemetryWidget.GAME_TIME) }
    // On a small phone with large text its row would be the turn card's second line.
    if (minute != null && !fit.tightTurn) HudScale { GameClock(minute, hud.drive.fresh) }
}

/** The buttons that lead elsewhere: the game's buttons, the search and the settings. For a row. */
@Composable
internal fun PlaceButtons(hud: Hud) {
    val state = hud.state
    OverlayButton(
        stringResource(R.string.button_box_title),
        { state.side = if (state.side == SidePanel.BUTTONS) null else SidePanel.BUTTONS },
        emphasized = state.side == SidePanel.BUTTONS,
    ) { tint -> ButtonBoxGlyph(tint) }
    OverlayButton(stringResource(R.string.map_action_navigate), { state.side = SidePanel.SEARCH }) { tint -> SearchGlyph(tint) }
    OverlayButton(settingsWords(), hud.actions.onSettings) { tint -> SettingsGlyph(tint) }
}

@Composable
internal fun PlaceButtonsRow(hud: Hud) {
    Row(Modifier.offset(x = hud.room.bleed), horizontalArrangement = Arrangement.spacedBy(hud.room.buttonGap)) { PlaceButtons(hud) }
}

/** What stands in the top right corner: the clock, the state and the buttons that lead elsewhere. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TopCluster(hud: Hud, fit: HudFit, oneRow: Boolean = false) {
    val room = hud.room
    if (fit.wide && !room.besidePanel) {
        // The chip's words change length, so it goes first: the buttons stay where the thumb finds them.
        Row(Modifier.offset(y = -room.bleed), horizontalArrangement = Arrangement.spacedBy(ButtonGap), verticalAlignment = Alignment.CenterVertically) {
            Clock(hud, fit)
            StateChip(hud)
            PlaceButtonsRow(hud)
        }
    } else {
        // Kept narrow, whatever the chip says: the turn card beside it keeps its room. Beside the panel it may be
        // as wide as the cards under it, which the turn keeps clear of anyway: large text needs that for one row.
        val most = if (oneRow || (room.besidePanel && !fit.offersBeside)) maxOf(room.buttonRun, PanelClusterWidth) else room.buttonRun
        Column(Modifier.widthIn(max = most), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(room.buttonGap)) {
            // Side by side while both fit over the buttons; a long state goes under the clock.
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Clock(hud, fit)
                StateChip(hud)
            }
            // The panel stands where the buttons do, and has its own way to close.
            if (!room.besidePanel) PlaceButtonsRow(hud)
        }
    }
}

/** Voice guidance on or off, while there is a route to tell of; [visible] false hides it all the same. */
@Composable
internal fun VoiceButton(hud: Hud, visible: Boolean = true) {
    Appear(visible && hud.drive.route != null) {
        OverlayButton(
            description = stringResource(if (hud.voiceOn) R.string.nav_voice_off else R.string.nav_voice_on),
            onClick = { hud.actions.onVoiceOn(!hud.voiceOn) },
            emphasized = hud.voiceOn,
        ) { tint -> VoiceGlyph(hud.voiceOn, tint) }
    }
}

/** Back to the truck: only after the map was moved by hand. */
@Composable
internal fun RecenterButton(hud: Hud, visible: Boolean = true) {
    val state = hud.state
    Appear(visible && hud.drive.marker != null && !state.following) {
        OverlayButton(stringResource(R.string.map_action_recenter), { state.following = true }) { tint -> RecenterGlyph(tint) }
    }
}

/** Only the way the map is looked at. Going back to the truck is the [RecenterButton]'s. */
@Composable
internal fun CompassButton(state: MapScreenState) {
    OverlayButton(
        description = stringResource(
            when {
                state.headingUp || state.turnedByHand -> R.string.map_action_north_up
                state.following -> R.string.map_action_heading_up
                else -> R.string.map_action_tilt
            },
        ),
        onClick = { if (state.turnedByHand) state.northRequest++ else state.headingUp = !state.headingUp },
    ) { tint -> CompassGlyph({ state.bearing }, tint) }
}

/**
 * The map's own buttons side by side. The compass is at the edge of the screen, the right one or, [atStart], the left, and the two
 * that come and go join it from the middle.
 */
@Composable
internal fun SideRow(hud: Hud, atStart: Boolean = false) {
    Row(horizontalArrangement = Arrangement.spacedBy(hud.room.buttonGap)) {
        if (atStart) CompassButton(hud.state) else RecenterButton(hud)
        VoiceButton(hud)
        if (atStart) RecenterButton(hud) else CompassButton(hud.state)
    }
}

/**
 * The map's own buttons down the side. The compass never moves: down the side it is between the two that come and go, whose
 * places are kept; where the buttons share a corner it is the last, and they join it from outside.
 */
@Composable
internal fun SideButtons(hud: Hud, fit: HudFit, modifier: Modifier) {
    val room = hud.room
    BoxWithConstraints(modifier.offset(x = room.bleed)) {
        val column = maxHeight >= room.buttonRun
        if (column && fit.wide) {
            Column(Modifier.align(Alignment.CenterEnd).padding(end = room.clear), verticalArrangement = Arrangement.spacedBy(room.buttonGap)) {
                Box(Modifier.size(room.buttonSize)) { VoiceButton(hud) }
                CompassButton(hud.state)
                Box(Modifier.size(room.buttonSize)) { RecenterButton(hud) }
            }
        } else if (column) {
            Column(Modifier.align(Alignment.BottomEnd), verticalArrangement = Arrangement.spacedBy(room.buttonGap)) {
                RecenterButton(hud)
                VoiceButton(hud)
                CompassButton(hud.state)
            }
        } else if (!room.besidePanel || maxHeight >= room.buttonSize) {
            // A short screen has no room for a column of buttons above the cards. Where the panel leaves
            // none for a row either, the buttons wait until it is closed: the state is not to be covered.
            Box(Modifier.align(Alignment.BottomEnd).padding(end = room.clear).overflowUp()) { SideRow(hud) }
        }
    }
}

/** A button that pops in and out instead of appearing at once. */
@Composable
internal fun Appear(visible: Boolean, content: @Composable () -> Unit) {
    AnimatedVisibility(
        visible = visible,
        enter = scaleIn(tween(180), initialScale = 0.6f) + fadeIn(tween(180)),
        exit = scaleOut(tween(140), targetScale = 0.6f) + fadeOut(tween(120)),
    ) { content() }
}

/**
 * Rests the bottom of the content on the bottom of the room it is given, and lets it rise out of the top when the room is
 * shorter than it is, so a button group is never half under the bar below.
 */
private fun Modifier.overflowUp(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(minHeight = 0, maxHeight = Constraints.Infinity))
    val height = if (constraints.hasBoundedHeight) minOf(constraints.maxHeight, placeable.height) else placeable.height
    layout(placeable.width, height) { placeable.place(0, height - placeable.height) }
}

/** The clock and the state side by side in large text. */
private val PanelClusterWidth = 248.dp
