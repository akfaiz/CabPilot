package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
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
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** A small card with one figure: a picture, the figure and, when it needs saying, what it is about. */
@Composable
internal fun FigurePill(figure: String?, words: String?, description: String, alert: Boolean, fresh: Boolean, onClick: (() -> Unit)? = null, narrow: Boolean = false, glyph: @Composable (Color, Dp) -> Unit) {
    when (LocalPanelStyle.current) {
        DashboardStyle.MODERN -> return ModernFigure(figure, words, description, alert, fresh, onClick, glyph)
        DashboardStyle.RETRO -> return RetroFigure(figure, words, description, alert, fresh, onClick, glyph)
        null -> Unit
    }
    val small = LocalSmallOverlay.current
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "pillFresh")
    val ink = if (alert) StatusColors.problem else Cab.colors.ink
    val spoken = Modifier.describedButton(description, onClick)
    Panel(spoken, shape = if (small) CabShapes.inner else CabShapes.button, elevation = OverlayElevation) {
        Row(
            Modifier.pressable(onClick).heightIn(min = if (small) 32.dp else 42.dp).padding(horizontal = if (narrow) 8.dp else if (small) 12.dp else 16.dp, vertical = if (small) 4.dp else 7.dp).graphicsLayer { alpha = visibility.value },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(if (small) 8.dp else 12.dp),
        ) {
            glyph(ink, if (small) 20.dp else 26.dp)
            if (figure != null) Text(figure, style = TabularNumbers.copy(fontSize = if (small) 16.sp else 19.sp, lineHeight = if (small) 20.sp else 24.sp, fontWeight = FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
            if (words != null) Text(words, style = if (small) CabType.caption else CabType.label, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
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

/** Which time left a card is about. */
enum class RestTimes { BREAK, SLEEP, BOTH }

/**
 * The times left to the break and to the sleep: a card each, or one with both pictures where they are the same.
 * [onOpen] is told which one was pressed.
 */
@Composable
fun RestPills(readings: Readings, fresh: Boolean, onOpen: (RestTimes) -> Unit, brief: Boolean = false) {
    val both = readings.breakMinutes?.takeIf { readings.restsMerged }
    if (both == null) {
        BreakPill(readings, fresh, brief) { onOpen(RestTimes.BREAK) }
        SleepPill(readings, fresh, brief) { onOpen(RestTimes.SLEEP) }
        return
    }
    RestPill(both, R.string.unit_break_sleep, R.string.unit_break_sleep_due, fresh, brief, { onOpen(RestTimes.BOTH) }) { ink, size -> RestTimesGlyph(RestTimes.BOTH, ink, size) }
}

/** A parking sign for the break, a bed for the sleep, or the two side by side. */
@Composable
fun RestTimesGlyph(times: RestTimes, color: Color, size: Dp) {
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (times != RestTimes.SLEEP) BreakGlyph(color, size)
        if (times != RestTimes.BREAK) RestGlyph(color, size)
    }
}

/** The game time left to the next mandatory break. Nothing when the game does not say, or it is hidden. */
@Composable
private fun BreakPill(readings: Readings, fresh: Boolean, brief: Boolean, onClick: () -> Unit) {
    val minutes = readings.breakMinutes?.takeIf { readings.showsBreak } ?: return
    RestPill(minutes, R.string.unit_break, R.string.unit_break_due, fresh, brief, onClick) { ink, size -> RestTimesGlyph(RestTimes.BREAK, ink, size) }
}

/** The game time left until the driver has to sleep. Nothing when the game does not say, or it is hidden. */
@Composable
private fun SleepPill(readings: Readings, fresh: Boolean, brief: Boolean, onClick: () -> Unit) {
    val minutes = readings.sleepMinutes?.takeIf { readings.showsSleep } ?: return
    RestPill(minutes, R.string.unit_sleep, R.string.unit_sleep_due, fresh, brief, onClick) { ink, size -> RestTimesGlyph(RestTimes.SLEEP, ink, size) }
}

/** The time left to a rest. Within the last hour it turns red and [dueWords] say so, unless it is [brief]. */
@Composable
private fun RestPill(minutes: Int, words: Int, dueWords: Int, fresh: Boolean, brief: Boolean, onClick: () -> Unit, glyph: @Composable (Color, Dp) -> Unit) {
    val due = Display.restIsDue(minutes)
    val value = restWords(minutes)
    val label = stringResource(if (due) dueWords else words)
    FigurePill(value, label.takeIf { due && !brief }, "$label $value", alert = due, fresh = fresh, onClick = onClick, glyph = glyph)
}

/** A time left to a rest. The game does not say what it sends once the time is up, so anything at or under zero reads "Now". */
@Composable
internal fun restWords(minutes: Int): String = when {
    minutes <= 0 -> stringResource(R.string.rest_now)
    minutes < 60 -> stringResource(R.string.nav_time_min, minutes)
    else -> stringResource(R.string.rest_time, minutes / 60, minutes % 60)
}
