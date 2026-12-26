package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.BreakGlyph
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RestGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.durationWords
import com.akfaiz.cabpilot.ui.components.restWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors

/**
 * What the pressed times left are about: how long is left, when that is on the game's clock, how it compares with the way
 * to the job's destination, and a way to a place to rest ([onFindRest], null while there is none to ask for). It
 * follows the readings while it is open, and closes once the game tells neither time. Two that are the same are said once.
 */
@Composable
fun RestDetail(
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
    val breakMinutes = readings.breakMinutes?.takeIf { readings.showsBreak }
    val sleepMinutes = readings.sleepMinutes?.takeIf { readings.showsSleep }
    if (breakMinutes == null && sleepMinutes == null) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }
    val both = breakMinutes != null && sleepMinutes != null
    val title = stringResource(if (both) R.string.rest_detail_both else if (breakMinutes != null) R.string.rest_detail_break else R.string.rest_detail_sleep)
    DetailCard(
        title = title,
        glyph = { color, size -> if (breakMinutes != null) BreakGlyph(color, size) else RestGlyph(color, size) },
        onDismiss = onDismiss,
        right = right,
        bottom = bottom,
        modifier = modifier,
        action = onFindRest?.let { find -> { ActionButton(stringResource(R.string.nav_find_rest), find, Modifier.fillMaxWidth()) { RestGlyph(it, 20.dp) } } },
    ) {
        // Old figures are dimmed, as on the cards.
        val figures = Modifier.alpha(if (fresh) 1f else 0.45f)
        // Two that differ are told apart by name.
        val named = both && !readings.restsMerged
        breakMinutes?.let { RestFigures(if (named) stringResource(R.string.rest_detail_break) else null, it, gameTimeMinutes, game, figures) }
        sleepMinutes?.takeUnless { readings.restsMerged }?.let { RestFigures(if (named) stringResource(R.string.rest_detail_sleep) else null, it, gameTimeMinutes, game, figures) }
    }
}

@Composable
private fun RestFigures(name: String?, minutes: Int, gameTimeMinutes: Long?, game: GameFigures?, modifier: Modifier) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (name != null) Text(name, style = CabType.label)
        Figure(stringResource(R.string.rest_detail_left), restWords(minutes), alert = Display.restIsDue(minutes))
        // Once the time is up it is due now, which the line above says.
        val due = Display.gameMinuteOfDay(gameTimeMinutes, minutes)?.takeIf { minutes > 0 }
        if (due != null) Figure(stringResource(R.string.rest_detail_due), stringResource(R.string.game_clock, due / 60, due % 60))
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
