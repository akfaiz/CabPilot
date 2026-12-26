package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import com.akfaiz.cabpilot.ui.components.HudScale

/** The two panels, wherever the screen has room for them. */
internal class SidePanels(
    val search: @Composable (Modifier, narrow: Boolean) -> Unit,
    val buttons: @Composable (Modifier) -> Unit,
) {
    @Composable
    fun Show(which: SidePanel, modifier: Modifier, narrow: Boolean) {
        if (which == SidePanel.BUTTONS) buttons(modifier) else search(modifier, narrow)
    }
}

/** The search for a place. */
@Composable
internal fun SearchPanel(hud: Hud, manifest: VectorManifest, onSearch: (query: String) -> Unit, modifier: Modifier, narrow: Boolean) {
    val state = hud.state
    // A narrow screen has no room for the panel beside what was picked in it, so it gives way.
    val giveWay = {
        state.checkpoints = null
        if (!hud.room.panelStays) state.side = null
    }
    NavigationPanel(
        search = hud.drive.live.search,
        // As for a long press: only on the map the game runs, and while the PC is there to answer.
        canAsk = hud.drive.canAsk,
        busy = state.lookingUp,
        onSearch = { query ->
            state.stopProblem = null
            state.checkpoints = null
            onSearch(query)
        },
        // What is picked is shown on the map, with the popup that leads there.
        onPick = { place ->
            giveWay()
            state.show(PlacePreview.ofPlace(place), manifest)
        },
        onFindStop = { kind ->
            giveWay()
            hud.actions.lookUp(kind)
        },
        checkpoints = state.checkpoints,
        onCheckpoints = hud.actions.byCheckpoints,
        // The pin of a result goes with the results.
        onClear = {
            onSearch("")
            if (state.preview?.current?.subject is PreviewSubject.Named) state.putDown(hud.room.dashboard)
        },
        onDismiss = {
            state.checkpoints = null
            state.side = null
        },
        modifier = modifier,
        narrow = narrow,
    )
}

/** The buttons under everything else on an upright screen. They take their height first, and the rest has what is left. */
@Composable
internal fun ColumnScope.PanelBelow(room: MapRoom, panels: SidePanels) {
    AnimatedVisibility(
        visible = room.buttonsBelow,
        enter = slideInVertically(tween(240)) { it } + fadeIn(tween(200)),
        exit = fadeOut(tween(120)),
    ) { panels.buttons(Modifier.padding(top = EdgeMargin).fillMaxWidth().heightIn(max = room.buttonsMost)) }
}

/**
 * The open panel at the right of the map, which [shown] says is the search or the buttons. A wide screen has room beside the map,
 * and the panel takes the place of the buttons along the top; a narrow one has none, and the panel covers it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PanelAtSide(room: MapRoom, panels: SidePanels, shown: SidePanel, place: PlacePreview?, choice: PlaceChoice) {
    Box(Modifier.fillMaxSize().safeDrawingPadding().padding(EdgeMargin)) {
        AnimatedVisibility(
            visible = room.sideOpen,
            modifier = Modifier.align(Alignment.TopEnd),
            enter = slideInHorizontally(tween(240)) { it } + fadeIn(tween(200)),
            exit = slideOutHorizontally(tween(180)) { it } + fadeOut(tween(140)),
        ) {
            if (!room.panelBeside) {
                // The buttons are pressed while driving: they leave the truck its half of the map.
                panels.Show(shown, if (shown == SidePanel.BUTTONS) Modifier.width(room.buttonsOverWidth) else Modifier.fillMaxWidth(), narrow = false)
            } else {
                // Beside the panel the map is too narrow for a popup clear of the turn and the cards: what the place is
                // stands under the panel instead, which gives it the height. The keyboard leaves no room for both.
                Column(Modifier.width(NavigationPanelWidth), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    panels.Show(shown, Modifier.fillMaxWidth().weight(1f, fill = false), narrow = false)
                    if (room.sideOpen && place != null && !WindowInsets.isImeVisible) {
                        HudScale { PlaceStrip(place, choice, brief = room.height < ShortHeight * 1.2f) }
                    }
                }
            }
        }
    }
}
