package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RestGlyph
import com.akfaiz.cabpilot.ui.components.RestTimes
import com.akfaiz.cabpilot.ui.components.RestTimesGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.durationWords
import com.akfaiz.cabpilot.ui.components.restWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/**
 * What a pressed time left is about, in a small card at the bottom right of the map: how long is left, when that is on the game's clock, how it compares
 * with the way to the job's destination, and a way to a place to rest ([onFindRest], null while there is none to
 * ask for). It follows the readings while it is open, and closes once the game stops telling the time it was about.
 *
 * It covers the whole map without taking its touches, and places the card itself: its right edge at [right] and its
 * bottom over [bottom], the top of the cards (pixels on the screen). Where there is too little room over them, it
 * starts under the top of the screen and lies over them. Both are read while placing.
 */
@Composable
fun RestDetail(
    times: RestTimes,
    readings: Readings,
    fresh: Boolean,
    gameTimeMinutes: Long?,
    game: GameFigures?,
    onFindRest: (() -> Unit)?,
    onDismiss: () -> Unit,
    right: () -> Int,
    bottom: () -> Int,
    modifier: Modifier = Modifier,
) {
    val breakMinutes = readings.breakMinutes?.takeIf { times != RestTimes.SLEEP && readings.showsBreak }
    val sleepMinutes = readings.sleepMinutes?.takeIf { times != RestTimes.BREAK && readings.showsSleep }
    if (breakMinutes == null && sleepMinutes == null) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }
    val together = times == RestTimes.BOTH && readings.restsMerged
    val title = stringResource(
        when (times) {
            RestTimes.BREAK -> R.string.rest_detail_break
            RestTimes.SLEEP -> R.string.rest_detail_sleep
            RestTimes.BOTH -> R.string.rest_detail_both
        },
    )
    val density = LocalDensity.current
    val gap = with(density) { CardGap.roundToPx() }
    val top = WindowInsets.safeDrawing.getTop(density) + gap
    Layout(
        content = {
            HudScale {
                Panel(Modifier.widthIn(max = CardWidth).semantics { paneTitle = title }, shape = CabShapes.button, elevation = OverlayElevation) {
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(Modifier.padding(start = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            RestTimesGlyph(times, Cab.colors.ink, 20.dp)
                            Text(title, style = CabType.label, modifier = Modifier.weight(1f))
                            GlyphButton(stringResource(R.string.nav_panel_close), onDismiss, color = Cab.colors.inkQuiet) { CloseGlyph(it) }
                        }
                        // Old figures are dimmed, as on the cards.
                        val figures = Modifier.padding(horizontal = 14.dp).alpha(if (fresh) 1f else 0.45f)
                        if (together) {
                            breakMinutes?.let { RestFigures(null, it, gameTimeMinutes, game, figures) }
                        } else {
                            // Two that have drifted apart while it was open are told apart by name.
                            val named = times == RestTimes.BOTH
                            breakMinutes?.let { RestFigures(if (named) stringResource(R.string.rest_detail_break) else null, it, gameTimeMinutes, game, figures) }
                            sleepMinutes?.let { RestFigures(if (named) stringResource(R.string.rest_detail_sleep) else null, it, gameTimeMinutes, game, figures) }
                        }
                        if (onFindRest != null) {
                            ActionButton(stringResource(R.string.nav_find_rest), onFindRest, Modifier.fillMaxWidth().padding(horizontal = 14.dp)) { RestGlyph(it, 20.dp) }
                        }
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

@Composable
private fun RestFigures(name: String?, minutes: Int, gameTimeMinutes: Long?, game: GameFigures?, modifier: Modifier) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (name != null) Text(name, style = CabType.label)
        Figure(stringResource(R.string.rest_detail_left), restWords(minutes), alert = Display.restIsDue(minutes))
        // Once the time is up it is due now, which the line above says.
        val due = Display.gameMinuteOfDay(gameTimeMinutes, minutes)?.takeIf { minutes > 0 }
        if (due != null) Figure(stringResource(R.string.rest_detail_due), stringResource(R.string.rest_detail_clock, due / 60, due % 60))
        val spare = Display.restSpareMinutes(game, minutes)
        if (spare != null) {
            val words = if (spare < 0) R.string.rest_detail_late else R.string.rest_detail_spare
            Text(
                stringResource(words, durationWords(kotlin.math.abs(spare) * 60f)),
                style = CabType.note,
                color = if (spare < 0) StatusColors.problem else Cab.colors.inkQuiet,
            )
        }
    }
}

/** How wide the card grows, and how far it stands off the cards under it and the top of the screen. */
private val CardWidth = 264.dp
private val CardGap = 8.dp

/** What a figure is, and the figure at the end of its line. */
@Composable
private fun Figure(words: String, value: String, alert: Boolean = false) {
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(words, style = CabType.note, color = Cab.colors.inkQuiet, modifier = Modifier.weight(1f))
        Text(value, style = TabularNumbers.copy(fontSize = 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.Bold), color = if (alert) StatusColors.problem else Cab.colors.ink, maxLines = 1, softWrap = false)
    }
}
