package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.DrivingView
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.ui.components.CheckGlyph
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.ScreenHeader
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.pageEnd
import com.akfaiz.cabpilot.ui.map.DrivingPreview
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import kotlin.math.ceil

/** A preview is as wide as this or wider: that of a wide screen needs more, as it is low. */
private val WideTile = 220.dp
private val UprightTile = 150.dp

/** The looks of the map are five, so a row of four would leave one by itself. */
private const val MOST_COLUMNS = 3

/**
 * Every look of the driving screen with a preview of it, those of the map and those of the dashboard. A press takes it at once, and stays here.
 *
 * The previews are few and each is a whole screen, so they come one at a time and then stay, also while they are scrolled out of sight.
 */
@Composable
fun DrivingViewScreen(settings: AppSettings, onSelect: (DrivingView) -> Unit, onBack: () -> Unit) {
    val window = LocalWindowInfo.current.containerSize
    val tile = if (window.width > window.height) WideTile else UprightTile
    // Which look is taken changes none of the previews, and so must not draw them all again.
    val alike = settings.withDrivingView(DrivingView.entries.first())
    val previewed = remember(alike) { alike }
    var drawn by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        while (drawn < DrivingView.entries.size) {
            // The frame between two of them is for the page itself, which may be moving.
            repeat(2) { withFrameNanos {} }
            drawn++
        }
    }
    Page(toEdge = true) {
        Column(Modifier.widthIn(max = 960.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ScreenHeader(stringResource(R.string.settings_driving_view), onBack)
            BoxWithConstraints(Modifier.weight(1f)) {
                val columns = (maxWidth / tile).toInt().coerceIn(1, MOST_COLUMNS)
                // A dashboard is seen on its side in an upright window too, and is as low there: on a phone it takes the whole row.
                val across = ceil(WideTile * columns / maxWidth).toInt().coerceIn(1, columns)
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).selectableGroup().padding(bottom = pageEnd()),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    for (mode in ScreenMode.entries) {
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            SectionTitle(stringResource(screenModeName(mode)))
                            Text(stringResource(screenModeNote(mode)), style = CabType.note, color = Cab.colors.inkQuiet)
                        }
                        val inRow = if (mode == ScreenMode.DASHBOARD) columns / across else columns
                        for (row in DrivingView.entries.filter { it.mode == mode }.chunked(inRow)) {
                            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                                for (view in row) ViewTile(view, previewed, drawn > view.ordinal, selected = view == settings.drivingView, Modifier.weight(1f)) { onSelect(view) }
                                // A row that is not full keeps its tiles as wide as the others.
                                repeat(inRow - row.size) { Spacer(Modifier.weight(1f)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** One look: its preview over its name, framed and ticked when it is the one. */
@Composable
private fun ViewTile(view: DrivingView, settings: AppSettings, drawn: Boolean, selected: Boolean, modifier: Modifier = Modifier, onSelect: () -> Unit) {
    val colors = Cab.colors
    Column(
        modifier.clip(CabShapes.button).selectable(selected = selected, role = Role.RadioButton, onClick = onSelect),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        DrivingPreview(
            view, settings,
            Modifier.border(if (selected) 3.dp else 1.dp, if (selected) colors.accent else colors.line, CabShapes.button).padding(3.dp).clip(CabShapes.inner).background(colors.soft),
            drawn,
        )
        Row(
            Modifier.fillMaxWidth().heightIn(min = 32.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(stringResource(drivingViewName(view)), Modifier.weight(1f), style = CabType.label, color = if (selected) colors.accent else colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (selected) CheckGlyph(colors.accent, 20.dp)
        }
    }
}

internal fun screenModeName(mode: ScreenMode): Int = when (mode) {
    ScreenMode.MAP -> R.string.screen_mode_map
    ScreenMode.DASHBOARD -> R.string.screen_mode_dashboard
}

private fun screenModeNote(mode: ScreenMode): Int = when (mode) {
    ScreenMode.MAP -> R.string.screen_mode_map_note
    ScreenMode.DASHBOARD -> R.string.screen_mode_dashboard_note
}

internal fun drivingViewName(view: DrivingView): Int = when (view) {
    DrivingView.DIGITAL -> R.string.layout_digital
    DrivingView.PANEL -> R.string.layout_panel
    DrivingView.LCD -> R.string.layout_lcd
    DrivingView.MINIMALIST -> R.string.layout_minimalist
    DrivingView.CLASSIC -> R.string.layout_classic
    DrivingView.MODERN -> R.string.dashboard_style_modern
    DrivingView.RETRO -> R.string.dashboard_style_retro
    DrivingView.SIGNS -> R.string.dashboard_style_signs
    DrivingView.VFD -> R.string.dashboard_style_vfd
    DrivingView.COCKPIT -> R.string.dashboard_style_cockpit
}
