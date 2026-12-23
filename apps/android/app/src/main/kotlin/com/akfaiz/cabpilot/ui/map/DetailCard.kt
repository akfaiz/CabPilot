package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** How wide the card grows, and how far it stands off the cards under it and the top of the screen. */
internal val DetailCardWidth = 264.dp
internal val DetailCardGap = 8.dp

/**
 * The small card at the bottom right of the map that says more about what was pressed: its picture and [title], a button
 * that closes it, [content], and under it what can be done about it ([action]), which stays in sight while the content
 * scrolls in too little room.
 *
 * It covers the whole map without taking its touches, and places the card itself: its right edge at [right] and its
 * bottom over [bottom], the top of the cards (pixels on the screen). Where there is too little room over them, it
 * starts under the top of the screen and lies over them. Both are read while placing.
 */
@Composable
internal fun DetailCard(
    title: String,
    glyph: @Composable (Color, Dp) -> Unit,
    onDismiss: () -> Unit,
    right: () -> Int,
    bottom: () -> Int,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val density = LocalDensity.current
    val gap = with(density) { DetailCardGap.roundToPx() }
    val top = WindowInsets.safeDrawing.getTop(density) + gap
    Layout(
        content = {
            HudScale {
                Panel(Modifier.widthIn(max = DetailCardWidth).semantics { paneTitle = title }, shape = CabShapes.button, elevation = OverlayElevation) {
                    Column(Modifier.padding(bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(Modifier.padding(start = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            glyph(Cab.colors.ink, 20.dp)
                            Text(title, style = CabType.label, modifier = Modifier.weight(1f))
                            GlyphButton(stringResource(R.string.nav_panel_close), onDismiss, color = Cab.colors.inkQuiet) { CloseGlyph(it) }
                        }
                        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
                        if (action != null) Box(Modifier.padding(horizontal = 14.dp)) { action() }
                    }
                }
            }
        },
        modifier = modifier.fillMaxSize(),
    ) { measurables, constraints ->
        val room = (constraints.maxHeight - top - gap).coerceAtLeast(0)
        val card = measurables.single().measure(Constraints(maxWidth = constraints.maxWidth, maxHeight = room))
        layout(constraints.maxWidth, constraints.maxHeight) {
            val left = (right() - card.width).coerceIn(0, maxOf(0, constraints.maxWidth - card.width))
            card.place(left, (bottom() - gap - card.height).coerceAtLeast(top))
        }
    }
}

/** What a figure is, and the figure at the end of its line. */
@Composable
internal fun Figure(words: String, value: String, alert: Boolean = false) {
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(words, style = CabType.note, color = Cab.colors.inkQuiet, modifier = Modifier.weight(1f))
        Text(value, style = TabularNumbers.copy(fontSize = 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.Bold), color = if (alert) StatusColors.problem else Cab.colors.ink, maxLines = 1, softWrap = false)
    }
}
