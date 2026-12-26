package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.background
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.StopGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.TripHead
import com.akfaiz.cabpilot.ui.components.TripLine
import com.akfaiz.cabpilot.ui.components.WayFigures
import com.akfaiz.cabpilot.ui.components.arrivalClock
import com.akfaiz.cabpilot.ui.components.durationWords
import com.akfaiz.cabpilot.ui.components.placeWords
import com.akfaiz.cabpilot.ui.components.wayWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import java.time.DayOfWeek
import java.time.format.TextStyle

/**
 * The arrival card grown to tell of the whole trip: when it ends and how long that still is, on the device's clock
 * and on the game's, what is left of the way, and the stops on it, each with a button that leaves it out ([onRemove], null
 * while the PC cannot be asked). The game's clock is left out where the game does not lead there. It stands where the
 * arrival is ([over]) or, where that is null, as the other details do; a press on it closes it.
 */
@Composable
internal fun TripDetail(
    route: RouteOnMap,
    fresh: Boolean,
    gameTimeMinutes: Long?,
    onRemove: ((Long) -> Unit)?,
    onDismiss: () -> Unit,
    right: () -> Int,
    bottom: () -> Int,
    over: () -> IntRect?,
    modifier: Modifier = Modifier,
) {
    val title = stringResource(R.string.trip_title)
    val close = stringResource(R.string.nav_panel_close)
    DetailPlace(right, bottom, modifier, over) {
        Panel(Modifier.widthIn(max = DetailCardWidth).semantics { paneTitle = title }, shape = CabShapes.card, elevation = OverlayElevation) {
            Column(
                Modifier.clickable(onClickLabel = close, onClick = onDismiss).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(top = 12.dp, bottom = 13.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // Old figures are dimmed, as on the card.
                Column(Modifier.alpha(if (fresh) 1f else 0.45f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    val share = route.tripShare
                    TripHead(arrivalClock(route), share?.percent, placeWords(route), small = false)
                    if (share != null) TripLine(share)
                    TripTimes(route, gameTimeMinutes)
                    Rule()
                    route.wayLeft?.let { WayFigures(it, small = false, named = true) }
                }
                if (route.stops.isNotEmpty()) {
                    Rule()
                    Stops(route, onRemove)
                }
            }
        }
    }
}

@Composable
private fun Rule() = Box(Modifier.fillMaxWidth().height(1.dp).background(Cab.colors.line))

/** The end and what is left of the trip, a line each, on the device's clock and on the game's. */
@Composable
private fun TripTimes(route: RouteOnMap, gameTimeMinutes: Long?) {
    val left = route.progress?.remainingTimeS ?: route.timeS
    val game = route.panelGame
    val ends = if (game != null && gameTimeMinutes != null) gameTimeMinutes + (game.timeS / 60).toLong() else null
    Table {
        if (game != null) TimesLine("", stringResource(R.string.trip_real_clock), stringResource(R.string.trip_game_clock), head = true)
        TimesLine(stringResource(R.string.nav_eta), arrivalClock(route) ?: "–", ends?.let { gameClock(it) })
        if (left != null) TimesLine(stringResource(R.string.trip_left), durationWords(left), game?.let { durationWords(it.timeS) })
    }
}

/** The three cells of a line of the [Table]. */
@Composable
private fun TimesLine(name: String, real: String, game: String?, head: Boolean = false) {
    val quiet = Cab.colors.inkQuiet
    val figures = TabularNumbers.copy(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold)
    Text(name, style = CabType.note, color = quiet)
    Text(real, style = if (head) CabType.caption else figures, color = if (head) quiet else Cab.colors.ink, textAlign = TextAlign.End)
    Text(game.orEmpty(), style = if (head) CabType.caption else figures.copy(fontSize = 14.sp, fontWeight = FontWeight.Medium), color = quiet, textAlign = TextAlign.End)
}

/**
 * Lines of three [cells]: a name, and two columns of figures at the end, each as wide as its longest figure. Where that
 * leaves the names less than a quarter of the width, the figures share the rest and go on in a second line.
 */
@Composable
private fun Table(cells: @Composable () -> Unit) {
    Layout(cells, Modifier.fillMaxWidth()) { measurables, constraints ->
        val gap = 14.dp.roundToPx()
        val lines = measurables.chunked(3)
        val wide = IntArray(3) { column -> lines.maxOf { it[column].maxIntrinsicWidth(Constraints.Infinity) } }
        val gaps = if (wide[2] > 0) 2 * gap else gap
        val room = (constraints.maxWidth - gaps - constraints.maxWidth / 4).coerceAtLeast(0)
        val wanted = wide[1] + wide[2]
        if (wanted > room) {
            wide[1] = (wide[1].toLong() * room / wanted).toInt()
            wide[2] = room - wide[1]
        }
        wide[0] = (constraints.maxWidth - gaps - wide[1] - wide[2]).coerceAtLeast(0)
        val placed = lines.map { line -> line.mapIndexed { column, cell -> cell.measure(Constraints.fixedWidth(wide[column])) } }
        val between = 4.dp.roundToPx()
        layout(constraints.maxWidth, placed.sumOf { line -> line.maxOf { it.height } } + between * (placed.size - 1)) {
            var y = 0
            for (line in placed) {
                val high = line.maxOf { it.height }
                line[0].place(0, y + (high - line[0].height) / 2)
                line[1].place(wide[0] + gap, y + (high - line[1].height) / 2)
                line[2].place(constraints.maxWidth - wide[2], y + (high - line[2].height) / 2)
                y += high + between
            }
        }
    }
}

/** The day and the time of day on the game's clock. */
@Composable
private fun gameClock(minutes: Long): String {
    val ofDay = Display.gameMinuteOfDay(minutes, 0) ?: 0
    val day = DayOfWeek.of(Display.gameDayOfWeek(minutes)).getDisplayName(TextStyle.SHORT_STANDALONE, LocalLocale.current.platformLocale)
    return stringResource(R.string.trip_day_and_time, day, stringResource(R.string.game_clock, ofDay / 60, ofDay % 60))
}

/** The stops on the way in order, the first with how far it is. */
@Composable
private fun Stops(route: RouteOnMap, onRemove: ((Long) -> Unit)?) {
    // Those asked to go: the PC sends the route without them once it has worked it out.
    var going by remember { mutableStateOf(emptySet<Long>()) }
    Text(stringResource(R.string.stops_detail_title), style = CabType.note, color = Cab.colors.inkQuiet)
    for (stop in route.stops) {
        val name = stop.label ?: stringResource(R.string.nav_title_user)
        val progress = route.progress.takeIf { stop == route.nextStop }
        val far = route.wayToNextStop.takeIf { progress != null }
        val long = progress?.viaTimeS
        StopLine(
            name = name,
            below = if (far != null && long != null) stringResource(R.string.nav_summary, wayWords(far), durationWords(long)) else null,
            kind = stop.kind,
        ) {
            GlyphButton(
                stringResource(R.string.stops_detail_remove, name),
                onClick = {
                    going = going + stop.id
                    onRemove?.invoke(stop.id)
                },
                // Its cross lines up with the figures over it.
                modifier = Modifier.offset(x = 12.dp),
                enabled = onRemove != null && stop.id !in going,
                color = Cab.colors.inkQuiet,
            ) { CloseGlyph(it) }
        }
    }
}

@Composable
private fun StopLine(name: String, below: String?, kind: StopKind?, end: @Composable () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        StopGlyph(kind, Cab.colors.accent, 20.dp)
        Column(Modifier.weight(1f)) {
            Text(name, style = CabType.label, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (below != null) Text(below, style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        end()
    }
}
