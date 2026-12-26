package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** A figure of a card and its picture; without a [figure] the picture stands alone. */
internal class PillFigure(val figure: String?, val alert: Boolean, val glyph: @Composable (Color, Dp) -> Unit)

/** A small card with one figure: a picture, the figure and, when it needs saying, what it is about. */
@Composable
internal fun FigurePill(figure: String?, words: String?, description: String, alert: Boolean, fresh: Boolean, onClick: (() -> Unit)? = null, narrow: Boolean = false, glyph: @Composable (Color, Dp) -> Unit) =
    FigurePill(listOf(PillFigure(figure, alert, glyph)), words, description, fresh, onClick, narrow)

/** The same with several [figures] that belong together, the [words] after the last. */
@Composable
internal fun FigurePill(figures: List<PillFigure>, words: String?, description: String, fresh: Boolean, onClick: (() -> Unit)? = null, narrow: Boolean = false) {
    when (LocalPanelStyle.current) {
        DashboardStyle.MODERN -> return ModernFigure(figures, words, description, fresh, onClick)
        DashboardStyle.RETRO -> return RetroFigure(figures, words, description, fresh, onClick)
        null -> Unit
    }
    val small = LocalSmallOverlay.current
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "pillFresh")
    Panel(Modifier.describedButton(description, onClick), shape = if (small) CabShapes.inner else CabShapes.button, elevation = OverlayElevation) {
        FigureRow(
            figures, words,
            Modifier.pressable(onClick).heightIn(min = if (small) 32.dp else 42.dp).padding(horizontal = if (narrow) 8.dp else if (small) 12.dp else 16.dp, vertical = if (small) 4.dp else 7.dp).graphicsLayer { alpha = visibility.value },
            gap = if (small) 8.dp else 12.dp,
        ) { one, said ->
            val ink = if (one.alert) StatusColors.problem else Cab.colors.ink
            one.glyph(ink, if (small) 20.dp else 26.dp)
            if (one.figure != null) Text(one.figure, style = TabularNumbers.copy(fontSize = if (small) 16.sp else 19.sp, lineHeight = if (small) 20.sp else 24.sp, fontWeight = FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
            if (said != null) Text(said, style = if (small) CabType.caption else CabType.label, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The [figures] of a card side by side, each with its picture [gap] away; one that has no room goes under the other. [draw] is told the words that go after it. */
@Composable
internal fun FigureRow(figures: List<PillFigure>, words: String?, modifier: Modifier, gap: Dp, draw: @Composable (PillFigure, String?) -> Unit) {
    FlowRow(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(gap * 2),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        for ((index, one) in figures.withIndex()) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(gap)) {
            draw(one, words.takeIf { index == figures.lastIndex })
        }
    }
}

/** How far it is to the next traffic light on the route. What the light shows is not known, so nothing here says it. */
@Composable
fun TrafficLightPill(distanceM: Double, fresh: Boolean) {
    val distance = distanceWords(distanceM.toFloat())
    FigurePill(distance, null, stringResource(R.string.nav_light_ahead, distance), alert = false, fresh = fresh) { ink, size -> TrafficLightGlyph(ink, size) }
}

/** The game's low fuel warning in words, and how far the fuel still goes; only how far when [brief]. Nothing while it is not lit, or the fuel is hidden. */
@Composable
fun LowFuelPill(readings: Readings, fresh: Boolean, onOpen: () -> Unit, brief: Boolean = false) {
    if (!readings.showsLowFuel) return
    val words = stringResource(if (readings.electric) R.string.unit_battery_low else R.string.unit_fuel_low)
    val range = readings.fuelRange?.let { stringResource(LocalUnits.current.longDistance, "%,d".format(it)) }
    FigurePill(range, words.takeUnless { brief && range != null }, listOfNotNull(words, range).joinToString(), alert = true, fresh = fresh, onClick = onOpen) { ink, size -> EnergyGlyph(readings.electric, ink, size) }
}

/**
 * The game time left to the next mandatory break, by a parking sign, and until the driver has to sleep, by a bed: one card
 * for both. Where they are the same only the break is shown, as it comes first. One within the last hour is red, and where
 * it stands alone words say so, unless it is [brief]; a sleep that comes before the destination is red too. Nothing when the game tells neither, or they are hidden.
 */
@Composable
fun RestPill(readings: Readings, fresh: Boolean, onOpen: () -> Unit, brief: Boolean = false) {
    val toBreak = readings.breakMinutes?.takeIf { readings.showsBreak }
    val toSleep = readings.sleepMinutes?.takeIf { readings.showsSleep }
    val merged = readings.restsMerged
    val figures = listOfNotNull(
        toBreak?.let { PillFigure(restWords(it), readings.breakAlert) { ink, size -> BreakGlyph(ink, size) } },
        toSleep?.takeUnless { merged }?.let { PillFigure(restWords(it), readings.sleepAlert) { ink, size -> RestGlyph(ink, size) } },
    )
    if (figures.isEmpty()) return
    val said = if (merged) listOfNotNull(toBreak?.let { restSaid(it, R.string.unit_break_sleep, R.string.unit_break_sleep_due) }) else listOfNotNull(
        toBreak?.let { restSaid(it, R.string.unit_break, R.string.unit_break_due) },
        toSleep?.let { restSaid(it, R.string.unit_sleep, R.string.unit_sleep_due) },
    )
    val warned = if (toSleep != null && TripWarning.SLEEP in readings.warnings) listOf(tripWarningWords(TripWarning.SLEEP, readings.electric)) else emptyList()
    val due = stringResource(if (toBreak != null) R.string.unit_break_due else R.string.unit_sleep_due)
    val alone = (toBreak ?: toSleep).takeIf { figures.size == 1 }
    FigurePill(figures, due.takeIf { !brief && alone != null && Display.restIsDue(alone) }, (said + warned).joinToString(), fresh, onOpen)
}

/** Why the truck will not get there, in words. */
@Composable
internal fun tripWarningWords(warning: TripWarning, electric: Boolean): String = stringResource(
    when (warning) {
        TripWarning.DEADLINE -> R.string.nav_warn_deadline
        TripWarning.SLEEP -> R.string.nav_warn_sleep
        TripWarning.FUEL -> if (electric) R.string.nav_warn_battery else R.string.nav_warn_fuel
    },
)

/** A time left as a screen reader says it. */
@Composable
private fun restSaid(minutes: Int, words: Int, dueWords: Int): String = "${stringResource(if (Display.restIsDue(minutes)) dueWords else words)} ${restWords(minutes)}"

/** A time left to a rest. The game does not say what it sends once the time is up, so anything at or under zero reads "Now". */
@Composable
internal fun restWords(minutes: Int): String = when {
    minutes <= 0 -> stringResource(R.string.rest_now)
    minutes < 60 -> stringResource(R.string.nav_time_min, minutes)
    else -> stringResource(R.string.rest_time, minutes / 60, minutes % 60)
}
