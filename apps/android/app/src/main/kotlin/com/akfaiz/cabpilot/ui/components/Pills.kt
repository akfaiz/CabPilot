package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TripWarning
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/**
 * A figure of a card and its picture; without a [figure] the picture stands alone. The [label] says what it is about where
 * there is room for it, on the round and the panel's cards, and a [share] of a whole, 0 to 1, is a ring around the picture on the round ones.
 */
internal class PillFigure(val figure: String?, val alert: Boolean, val label: String? = null, val share: Float? = null, val glyph: @Composable (Color, Dp) -> Unit)

/**
 * How the small cards over the map look: [PLAIN]; [ROUND], each picture on a disc and its label over the figure, beside the
 * rings of the digital layout; [PANEL], with the label too, beside the panel; or [LCD], in segments on glass, beside the display.
 * Those that are [joined] stand together on one card, with a line between two figures.
 */
enum class FigureStyle(val joined: Boolean) { PLAIN(false), ROUND(false), PANEL(true), LCD(true) }

val LocalFigureStyle = staticCompositionLocalOf { FigureStyle.PLAIN }

/** Whether a small card is a part of the one that [JoinedFigures] puts several on. */
private val LocalOnJoinedCard = staticCompositionLocalOf { false }

fun figureStyle(layout: MapLayout): FigureStyle = when (layout) {
    MapLayout.DIGITAL -> FigureStyle.ROUND
    MapLayout.PANEL -> FigureStyle.PANEL
    MapLayout.LCD -> FigureStyle.LCD
    MapLayout.MINIMALIST, MapLayout.CLASSIC -> FigureStyle.PLAIN
}

/** A small card with one figure: a picture, the figure and, when it needs saying, what it is about. */
@Composable
internal fun FigurePill(figure: String?, words: String?, description: String, alert: Boolean, fresh: Boolean, onClick: (() -> Unit)? = null, narrow: Boolean = false, label: String? = null, share: Float? = null, glyph: @Composable (Color, Dp) -> Unit) =
    FigurePill(listOf(PillFigure(figure, alert, label, share, glyph)), words, description, fresh, onClick, narrow)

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
    when (LocalFigureStyle.current) {
        FigureStyle.ROUND -> return RoundPill(figures, words, description, visibility, onClick, narrow)
        FigureStyle.PANEL, FigureStyle.LCD ->
            return if (LocalOnJoinedCard.current) JoinableFigures(figures, words, description, visibility, onClick, narrow)
            else JoinedCard(Modifier) { JoinableFigures(figures, words, description, visibility, onClick, narrow) }
        FigureStyle.PLAIN -> Unit
    }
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

/** The card of the digital layout. A small one has no room for the labels, and says only the [words] beside its figure. */
@Composable
private fun RoundPill(figures: List<PillFigure>, words: String?, description: String, visibility: State<Float>, onClick: (() -> Unit)?, narrow: Boolean) {
    val small = LocalSmallOverlay.current
    // A picture that stands alone has no disc, and so the same room on both sides.
    val alone = figures.all { it.figure == null }
    val edge = if (narrow) 8.dp else if (small) 12.dp else 18.dp
    val inset = if (small) 3.dp else 8.dp
    Panel(Modifier.describedButton(description, onClick), shape = CabShapes.pill, elevation = OverlayElevation) {
        FigureRow(
            figures, words,
            Modifier.pressable(onClick).heightIn(min = if (small) 32.dp else 56.dp).padding(start = if (alone) edge else inset, end = edge, top = inset, bottom = inset).graphicsLayer { alpha = visibility.value },
            gap = if (small) 7.dp else 10.dp,
        ) { one, said ->
            val ink = if (one.alert) StatusColors.problem else Cab.colors.ink
            if (one.figure == null) one.glyph(ink, if (small) 20.dp else 26.dp) else FigureDisc(one, ink, if (small) 26.dp else 40.dp)
            LabelledFigure(one, said, ink, small)
        }
    }
}

/** What stands beside a figure's picture: the label over the figure or, where the card is [small], the figure and what is [said] of it. */
@Composable
private fun LabelledFigure(one: PillFigure, said: String?, ink: Color, small: Boolean) {
    val label = if (small) null else one.label ?: said
    if (label != null || one.figure != null) Column {
        if (label != null) Text(label, style = CabType.caption.copy(lineHeight = 16.sp), color = if (one.alert) ink else Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (one.figure != null) Text(one.figure, style = TabularNumbers.copy(fontSize = if (small) 16.sp else 19.sp, lineHeight = if (small) 20.sp else 22.sp, fontWeight = FontWeight.Bold), color = ink, maxLines = 1, softWrap = false)
    }
    if (small && said != null) Text(said, style = CabType.caption, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

private val GlassShape = RoundedCornerShape(12.dp)

@Composable
private fun JoinedCard(modifier: Modifier, content: @Composable () -> Unit) {
    val small = LocalSmallOverlay.current
    Panel(modifier, shape = if (small) CabShapes.button else CabShapes.card, elevation = OverlayElevation) {
        Box(if (LocalFigureStyle.current == FigureStyle.LCD) Modifier.glass(if (small) 3.dp else 5.dp, GlassShape) else Modifier) { content() }
    }
}

private val DividerWidth = 1.dp

/** One card for all the small ones in [content], with a line between two that stand side by side; those a row has no room for go to the next. */
@Composable
internal fun JoinedFigures(modifier: Modifier, content: @Composable () -> Unit) {
    JoinedCard(modifier) {
        CompositionLocalProvider(LocalOnJoinedCard provides true) { FlowRow { content() } }
    }
}

/** The figures of a joined card, without the card. */
@Composable
private fun JoinableFigures(figures: List<PillFigure>, words: String?, description: String, visibility: State<Float>, onClick: (() -> Unit)?, narrow: Boolean) {
    val small = LocalSmallOverlay.current
    val lcd = LocalFigureStyle.current == FigureStyle.LCD
    val side = if (narrow) 8.dp else if (small) 11.dp else if (lcd) 13.dp else 16.dp
    val line = if (lcd) Lcd.rim else Cab.colors.line
    val cell = Modifier
        // Every one has the line at its start. That of the first in a row falls outside the card, which cuts it off.
        .offset(x = -DividerWidth)
        .drawBehind {
            val inset = size.height * 0.2f
            drawRect(line, Offset(0f, inset), Size(DividerWidth.toPx(), size.height - inset * 2))
        }
        .heightIn(min = if (lcd) (if (small) 32.dp else 46.dp) else if (small) 36.dp else 58.dp)
        .padding(horizontal = side, vertical = if (small) 4.dp else 8.dp)
        .graphicsLayer { alpha = visibility.value }
    val gap = if (small) 7.dp else if (lcd) 9.dp else 11.dp
    val draw: @Composable (PillFigure, String?) -> Unit = { one, said ->
        val ink = if (lcd) Lcd.ink(one.alert) else if (one.alert) StatusColors.problem else Cab.colors.ink
        one.glyph(ink, if (small) 20.dp else if (lcd) 24.dp else 26.dp)
        if (lcd) {
            if (one.figure != null) SegmentWords(one.figure, with(LocalDensity.current) { (if (small) 16.sp else 20.sp).toDp() }, ink, Lcd.ghost)
            if (said != null) Text(said, style = CabType.caption, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
        } else {
            LabelledFigure(one, said, ink, small)
        }
    }
    FlowRow(Modifier.describedButton(description, onClick).pressable(onClick)) {
        // Pictures alone, as those of the lamps, are one thing.
        if (figures.all { it.figure == null }) FigureRow(figures, words, cell, gap, draw)
        else for ((index, one) in figures.withIndex()) Row(cell, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(gap)) {
            draw(one, words.takeIf { index == figures.lastIndex })
        }
    }
}

/** The picture of a figure on a round ground, or in a ring of the figure's share. */
@Composable
private fun FigureDisc(one: PillFigure, ink: Color, size: Dp) {
    val ground = Cab.colors.soft
    val track = Cab.colors.line
    val fill = if (one.alert) ink else Cab.colors.accent
    Box(
        Modifier.size(size).drawBehind {
            if (one.share == null) return@drawBehind drawCircle(ground)
            val line = Stroke(this.size.width * 0.115f)
            val edge = Offset(line.width / 2, line.width / 2)
            val ring = Size(this.size.width - line.width, this.size.height - line.width)
            drawArc(track, 0f, 360f, useCenter = false, topLeft = edge, size = ring, style = line)
            drawArc(fill, -90f, 360f * one.share.coerceIn(0f, 1f), useCenter = false, topLeft = edge, size = ring, style = line)
        },
        contentAlignment = Alignment.Center,
    ) { one.glyph(ink, size * 0.54f) }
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
fun TrafficLightPill(distanceM: Float, fresh: Boolean) {
    val distance = distanceWords(distanceM)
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
        toBreak?.let { PillFigure(restWords(it), readings.breakAlert, if (merged) restLabel(it, R.string.unit_break_sleep, R.string.unit_break_sleep_due) else restLabel(it, R.string.unit_break, R.string.unit_break_due)) { ink, size -> BreakGlyph(ink, size) } },
        toSleep?.takeUnless { merged }?.let { PillFigure(restWords(it), readings.sleepAlert, restLabel(it, R.string.unit_sleep, R.string.unit_sleep_due)) { ink, size -> RestGlyph(ink, size) } },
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

/** What a time left is about: the [words], or the [dueWords] once it is close. */
@Composable
private fun restLabel(minutes: Int, words: Int, dueWords: Int): String = stringResource(if (Display.restIsDue(minutes)) dueWords else words)

/** A time left as a screen reader says it. */
@Composable
private fun restSaid(minutes: Int, words: Int, dueWords: Int): String = "${restLabel(minutes, words, dueWords)} ${restWords(minutes)}"

/** A time left to a rest. The game does not say what it sends once the time is up, so anything at or under zero reads "Now". */
@Composable
internal fun restWords(minutes: Int): String = when {
    minutes <= 0 -> stringResource(R.string.rest_now)
    minutes < 60 -> stringResource(R.string.nav_time_min, minutes)
    else -> stringResource(R.string.rest_time, minutes / 60, minutes % 60)
}
