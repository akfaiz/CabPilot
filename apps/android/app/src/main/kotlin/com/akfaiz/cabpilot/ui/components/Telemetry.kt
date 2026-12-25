package com.akfaiz.cabpilot.ui.components

import android.text.format.DateFormat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.WayLength
import com.akfaiz.cabpilot.core.presentation.length
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.duration
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import java.util.Date

/**
 * How far the cards that are read at a glance while driving grow with the text size setting. Larger text still shows
 * larger, but a card at twice the size would take over a phone's screen and push the map and its buttons out.
 */
const val HudMaxFontScale = 1.5f

/** Shows [content] with text growing no further than [HudMaxFontScale]. */
@Composable
fun HudScale(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, minOf(density.fontScale, HudMaxFontScale)), content = content)
}

/** Where the route leads: its own label, or what kind of destination it is. */
@Composable
internal fun placeWords(route: RouteOnMap): String = route.label ?: stringResource(
    when (route.source) {
        DestinationSource.JOB -> R.string.nav_title_job
        DestinationSource.USER -> R.string.nav_title_user
        else -> R.string.nav_title_unknown
    },
)

/**
 * The next maneuver: its arrow, how far to it, what to do there and the lanes to do it from. On a [low] screen, where
 * other things stand right under it, the lanes take the place of the words, so that it grows no taller for them.
 */
@Composable
fun TurnCard(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true, tight: Boolean = false, low: Boolean = false) {
    // Its width is its room, up to 440 dp; where that is under 260 dp, or [tight], the card draws smaller.
    BoxWithConstraints(modifier.widthIn(max = 440.dp)) {
        val small = LocalSmallOverlay.current
        // Nor is it ever cut where a short screen leaves less than its two lines take.
        val lowLanes = low && turn.lanes.isNotEmpty()
        val compact = !small && (tight || lowLanes || maxWidth < 260.dp || maxHeight < 36.dp + 70.dp * LocalDensity.current.fontScale)
        // The lanes say it with the big arrow where there is no height for the words as well.
        val brief = lowLanes || (turn.lanes.isNotEmpty() && maxHeight < 80.dp + 70.dp * LocalDensity.current.fontScale)
        val what = maneuverWords(turn.turn, turn.exit)
        val side = if (small) 14.dp else if (compact) 12.dp else 20.dp
        val laneSize = minOf(if (small || lowLanes) 28.dp else if (compact) 34.dp else 46.dp, (maxWidth - side * 2) / maxOf(turn.lanes.size, 1))
        // The figures are old once the PC has gone quiet: dimmed as the dials' are, never as if they were current.
        val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "turnCardFresh")
        Panel(
            Modifier.widthIn(min = if (small) 0.dp else minOf(260.dp, maxWidth)).semantics(mergeDescendants = true) {},
            shape = if (small) CabShapes.button else CabShapes.card,
            elevation = OverlayElevation,
        ) {
            Column(
                Modifier.padding(horizontal = side, vertical = if (small) 8.dp else if (compact) 12.dp else 18.dp).graphicsLayer { alpha = visibility.value },
                verticalArrangement = Arrangement.spacedBy(if (small || compact) 4.dp else 10.dp),
            ) {
                Row(
                    if (brief) Modifier.semantics { contentDescription = what } else Modifier,
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (small) 12.dp else if (compact) 10.dp else 22.dp),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, if (small) 32.dp else if (compact) 44.dp else 56.dp)
                    // There, with no turn left to take: a distance would only contradict it.
                    if (route.arrived && turn.turn == null) {
                        Text(stringResource(R.string.nav_arrived), style = if (small) CabType.title else CabType.screen, maxLines = 2)
                    } else if (turn.turn?.boards == true && turn.distanceToManeuverM <= 0.0) {
                        // At the terminal or aboard: there is no distance left to drive to it.
                        Text(maneuverWords(turn.turn, turn.exit), style = CabType.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    } else Column {
                        // Never wrapped or cut: "13" for 130 m would be wrong, and the unit is part of the figure.
                        Text(
                            distanceWords(turn.distanceToManeuverM.toFloat()),
                            style = TabularNumbers.copy(
                                fontSize = if (small) 22.sp else if (compact) 32.sp else 38.sp,
                                lineHeight = if (small) 26.sp else if (compact) 36.sp else 42.sp,
                                fontWeight = FontWeight.Bold,
                            ),
                            maxLines = 1,
                            softWrap = false,
                        )
                        // Only what to do. Where the route ends is said with the arrival, not as if it were this exit's sign.
                        if (!brief) Text(
                            what,
                            style = CabType.title.copy(
                                fontWeight = FontWeight.Normal,
                                fontSize = if (small) 15.sp else if (compact) 17.sp else 22.sp,
                                lineHeight = if (small) 20.sp else if (compact) 22.sp else 28.sp,
                            ),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (turn.lanes.isNotEmpty()) LaneArrows(turn.lanes, turn.turn, turn.arrow, laneSize)
            }
        }
    }
}

/**
 * The next maneuver in one line, as wide as its room: for the top of the dashboard's map, where the road ahead has to
 * stay in sight. What to do goes under the distance where the two do not fit beside each other.
 */
@Composable
fun TurnStrip(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true) {
    val small = LocalSmallOverlay.current
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "turnStripFresh")
    BoxWithConstraints(modifier) {
        // The number of a roundabout's exit ends the longest of the words: it must not be cut.
        val stacked = maxWidth < (if (small) 220.dp else 260.dp) * LocalDensity.current.fontScale
        val side = if (small) 10.dp else 12.dp
        val laneSize = minOf(if (small) 28.dp else 34.dp, (maxWidth - side * 2) / maxOf(turn.lanes.size, 1))
        Panel(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, shape = CabShapes.button, elevation = OverlayElevation) {
            Column(Modifier.padding(horizontal = side, vertical = if (small) 5.dp else 8.dp).graphicsLayer { alpha = visibility.value }) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (small) 8.dp else 10.dp),
                ) {
                    ManeuverGlyph(turn.turn, turn.exit, Cab.colors.ink, if (small) 28.dp else 36.dp)
                    val words: @Composable (String, Modifier) -> Unit = { text, wordsModifier ->
                        Text(
                            text,
                            wordsModifier,
                            style = CabType.title.copy(fontWeight = FontWeight.Normal, fontSize = if (small) 14.sp else 15.sp, lineHeight = if (small) 17.sp else 19.sp),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    val distance: @Composable () -> Unit = {
                        Text(
                            distanceWords(turn.distanceToManeuverM.toFloat()),
                            style = TabularNumbers.copy(fontSize = if (small) 22.sp else 28.sp, lineHeight = if (small) 26.sp else 33.sp, fontWeight = FontWeight.Bold),
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                    when {
                        // The same two cases without a distance as on [TurnCard].
                        route.arrived && turn.turn == null -> words(stringResource(R.string.nav_arrived), Modifier)
                        turn.turn?.boards == true && turn.distanceToManeuverM <= 0.0 -> words(maneuverWords(turn.turn, turn.exit), Modifier)
                        stacked -> Column {
                            distance()
                            words(maneuverWords(turn.turn, turn.exit), Modifier)
                        }
                        else -> {
                            distance()
                            words(maneuverWords(turn.turn, turn.exit), Modifier.weight(1f))
                        }
                    }
                }
                if (turn.lanes.isNotEmpty()) LaneArrows(turn.lanes, turn.turn, turn.arrow, laneSize)
            }
        }
    }
}

/** What a screen reader says of a reading or a card, which can be pressed for its details where [onClick] is given. */
@Composable
internal fun Modifier.describedButton(description: String, onClick: (() -> Unit)?): Modifier {
    val label = onClick?.let { stringResource(R.string.detail_show) }
    // Cleared semantics take the press with them, so it is said again here.
    return clearAndSetSemantics {
        contentDescription = description
        if (onClick != null) {
            role = Role.Button
            onClick(label) {
                onClick()
                true
            }
        }
    }
}

/** [Modifier.clickable] where there is something to do. It goes on the face, so the press is drawn in its shape. */
internal fun Modifier.pressable(onClick: (() -> Unit)?): Modifier = if (onClick == null) this else clickable(onClick = onClick)

/** The dashboard whose panel the small cards stand on; null over the map. On a panel nothing floats: they are a part of it, in its style. */
val LocalPanelStyle = staticCompositionLocalOf<DashboardStyle?> { null }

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

/**
 * When the truck gets there, and how far that is. The time of arrival is worked out from the PC's own route. How far
 * and how long are the game's own figures to the job's destination, the time said to be game time; without them (a
 * chosen point, or near the end) they are the PC's route's. A ferry or train is told apart from the road. Before the
 * truck's progress is known the planned ones stand, said so. There, it says only that and where. A point the player chose can be cleared, while the PC can be
 * asked to ([onClear] is null otherwise). While stops are to be made on the way, the next one stands first with how far it
 * is by the PC's route, and a press ([onStops]) tells of them all; [brief] leaves its
 * name to its picture. As a [strip] it is low and as wide as its room, the rest beside the time: the next stop then
 * stands in the place of where the route ends.
 */
@Composable
fun ArrivalCard(current: RouteOnMap, fresh: Boolean, onClear: (() -> Unit)?, onStops: () -> Unit, modifier: Modifier = Modifier, brief: Boolean = false, strip: Boolean = false) {
    // Old progress stays, dimmed: without it the arrival would jump back to the whole planned route.
    var lastLive by remember { mutableStateOf(current) }
    if (fresh) lastLive = current
    val route = if (fresh) current else lastLive
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "arrivalFresh")

    val progress = route.progress
    val time = progress?.remainingTimeS ?: route.timeS
    val arrives = time?.let { DateFormat.getTimeFormat(LocalContext.current).format(Date(System.currentTimeMillis() + (it * 1000).toLong())) }
    // How far and how long, as the truck's own dashboard counts them where it can.
    val game = route.panelGame
    val far = route.wayLeft?.let { wayWords(it) }
    val long = game?.let { stringResource(R.string.nav_game_time, durationWords(it.timeS)) } ?: time?.let { durationWords(it) }
    val line = when {
        route.arrived -> null
        route.offRoute -> stringResource(R.string.nav_off_route)
        far != null && long != null -> stringResource(R.string.nav_summary, far, long)
        else -> null
    }
    val place = placeWords(route)
    val planned = progress == null && !route.arrived
    val whole = if (!route.arrived && far != null && long != null) stringResource(R.string.nav_summary_description, place, far, long) else place
    val clock = arrives?.takeUnless { route.arrived }?.let { "${stringResource(if (planned) R.string.nav_planned else R.string.nav_eta)} $it" }
    val next = route.nextStop
    val nextName = next?.let { it.label ?: stringResource(R.string.nav_title_user) }
    val nextWay = route.wayToNextStop
    val nextFar = nextWay?.let { wayWords(it) }
    // With a ferry on the way there it is too long to stand beside the name: it gets a line of its own, or the name's
    // (in fewer words) where another line would push the buttons above into the turn card.
    val nextLong = nextWay != null && nextWay.crosses
    val nextNamed = !brief && !(nextLong && LocalDensity.current.fontScale > 1.3f)
    val nextBelow = nextFar?.takeIf { nextLong && nextNamed }
    val nextBeside = when {
        nextBelow != null -> null
        nextLong -> wayWords(nextWay, brief = true)
        else -> nextFar
    }
    val nextWords = nextName?.let { name -> stringResource(R.string.nav_next_stop, nextFar?.let { stringResource(R.string.nav_summary, name, it) } ?: name) }
    val openStops = onStops.takeIf { next != null }
    val description = listOfNotNull(nextWords, clock ?: stringResource(R.string.nav_arrived).takeIf { route.arrived }, line.takeIf { route.offRoute }, whole).joinToString()
    val small = LocalSmallOverlay.current
    val lines = if (small) CabType.note else CabType.body
    val nextStop: @Composable () -> Unit = {
        if (next != null && nextName != null) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val ink = Cab.colors.accent
                StopGlyph(next.kind, ink, if (small) 16.dp else 20.dp)
                // The name gives way, never how far it is or how many come after it.
                if (nextNamed || nextBeside == null) Text(nextName, style = if (small) CabType.caption else CabType.label, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (nextBeside != null) Text(nextBeside, style = if (small) CabType.caption else CabType.label, color = ink, maxLines = if (nextLong) 2 else 1, softWrap = nextLong, modifier = if (nextLong) Modifier.weight(1f, fill = false) else Modifier)
                val more = route.stops.size - 1
                if (more > 0) Text(stringResource(R.string.nav_more_stops, more), style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
            }
        }
    }
    val clearing = onClear.takeIf { route.source == DestinationSource.USER }
    val clear: @Composable (Modifier) -> Unit = { clearModifier ->
        if (clearing != null) GlyphButton(stringResource(R.string.nav_clear_description), clearing, clearModifier) { CloseGlyph(it) }
    }
    if (strip) {
        Panel(modifier, shape = CabShapes.button, elevation = OverlayElevation) {
            Row(Modifier.pressable(openStops), verticalAlignment = Alignment.CenterVertically) {
                val side = if (small) 10.dp else 14.dp
                Row(
                    // The clear button has room of its own around its cross.
                    Modifier.weight(1f).padding(start = side, end = if (clearing == null) side else 0.dp).padding(vertical = if (small) 5.dp else 8.dp).graphicsLayer { alpha = visibility.value }.describedButton(description, openStops),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (route.arrived) {
                        Text(stringResource(R.string.nav_arrived), style = CabType.label, maxLines = 1)
                    } else {
                        Column {
                            if (planned) Text(stringResource(R.string.nav_planned), style = CabType.note, color = Cab.colors.accent, maxLines = 1)
                            ClockFigure(arrives ?: "–", small)
                        }
                    }
                    Column(Modifier.weight(1f), horizontalAlignment = Alignment.End) {
                        nextStop()
                        // Where it takes a second line, a figure keeps its unit.
                        if (line != null) Text(line.replace(FigureAndUnit, "$1\u00A0"), style = CabType.caption, color = Cab.colors.inkQuiet, textAlign = TextAlign.End, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        if (next == null) Text(place, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                clear(Modifier)
            }
        }
        return
    }
    Panel(modifier, shape = if (small) CabShapes.button else CabShapes.card, elevation = OverlayElevation) {
        Row(Modifier.pressable(openStops), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.SpaceBetween) {
            Column(
                Modifier.weight(1f, fill = false)
                    .padding(horizontal = if (small) 14.dp else 20.dp)
                    .padding(top = if (small) 9.dp else 14.dp, bottom = if (small) 10.dp else 16.dp)
                    .graphicsLayer { alpha = visibility.value }
                    .describedButton(description, openStops),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                nextStop()
                if (nextBelow != null) Text(nextBelow, style = if (small) CabType.caption else CabType.label, color = Cab.colors.accent, maxLines = 2)
                if (route.arrived) {
                    Text(stringResource(R.string.nav_arrived), style = CabType.title, maxLines = 2)
                } else {
                    if (planned) Text(stringResource(R.string.nav_planned), style = CabType.caption, color = Cab.colors.accent)
                    Text(arrives ?: "–", style = TabularNumbers.copy(fontSize = if (small) 22.sp else 28.sp, lineHeight = if (small) 27.sp else 34.sp, fontWeight = FontWeight.Bold), maxLines = 1, softWrap = false)
                }
                if (line != null) Text(line, style = lines, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                // On a line of its own, as a long name is what gets cut off.
                Text(place, style = lines, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            clear(if (small) Modifier else Modifier.padding(top = 6.dp, end = 6.dp))
        }
    }
}

/** A figure and the space before its unit. */
private val FigureAndUnit = Regex("(\\d) ")

/** A time of day in large figures, its AM or PM, where the device's clock ends with them, smaller. */
@Composable
private fun ClockFigure(time: String, small: Boolean) {
    val figures = time.trimEnd { !it.isDigit() }.ifEmpty { time }
    val half = time.removePrefix(figures).trim()
    Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(figures, Modifier.alignByBaseline(), style = TabularNumbers.copy(fontSize = if (small) 20.sp else 25.sp, lineHeight = if (small) 24.sp else 30.sp, fontWeight = FontWeight.Bold), maxLines = 1, softWrap = false)
        if (half.isNotEmpty()) Text(half, Modifier.alignByBaseline(), style = CabType.caption, maxLines = 1, softWrap = false)
    }
}

@Composable
internal fun distanceWords(meters: Float): String {
    val units = LocalUnits.current
    val text = Display.distance(meters, units)
    return stringResource(if (text.long) units.longDistance else units.shortDistance, text.value)
}

/**
 * How far it is, the road, the ferries and the trains each with its own figure: never two as one. Where there is only
 * road, and where it is [brief], the road's figure stands without its name.
 */
@Composable
internal fun wayWords(way: WayLength, brief: Boolean = false): String {
    val road = distanceWords(way.roadM)
    val lines = listOf(
        way.ferryM to R.string.nav_part_ferry,
        way.trainM to R.string.nav_part_train,
        way.crossingM to R.string.nav_part_crossing,
    ).filter { (meters, _) -> meters > 0f }.map { (meters, words) -> stringResource(words, distanceWords(meters)) }
    val first = if (lines.isEmpty() || brief) road else stringResource(R.string.nav_part_road, road)
    return lines.fold(first) { all, next -> stringResource(R.string.nav_parts, all, next) }
}

/** As [wayWords], for a place the truck is not led to yet: that it is by road is said there too. */
@Composable
internal fun farWords(way: Way): String =
    if (way.length.crosses) wayWords(way.length) else stringResource(R.string.nav_by_road, distanceWords(way.roadM))

@Composable
internal fun durationWords(seconds: Float): String {
    val text = Display.duration(seconds)
    return if (text.hours > 0) stringResource(R.string.nav_time_h_min, text.hours, text.minutes) else stringResource(R.string.nav_time_min, text.minutes)
}

@Composable
private fun maneuverWords(turn: Turn?, exit: Int): String {
    if (turn == Turn.ROUNDABOUT && exit > 0) return stringResource(R.string.nav_maneuver_roundabout_exit, exit)
    return stringResource(
        when (turn) {
            Turn.LEFT -> R.string.nav_maneuver_left
            Turn.RIGHT -> R.string.nav_maneuver_right
            Turn.SLIGHT_LEFT -> R.string.nav_maneuver_slight_left
            Turn.SLIGHT_RIGHT -> R.string.nav_maneuver_slight_right
            Turn.SHARP_LEFT -> R.string.nav_maneuver_sharp_left
            Turn.SHARP_RIGHT -> R.string.nav_maneuver_sharp_right
            Turn.UTURN -> R.string.nav_maneuver_uturn
            Turn.FERRY -> R.string.nav_maneuver_ferry
            Turn.TRAIN -> R.string.nav_maneuver_train
            Turn.CROSSING -> R.string.nav_maneuver_crossing
            Turn.KEEP_LEFT -> R.string.nav_maneuver_keep_left
            Turn.KEEP_RIGHT -> R.string.nav_maneuver_keep_right
            Turn.STRAIGHT -> R.string.nav_maneuver_straight
            Turn.ROUNDABOUT -> R.string.nav_maneuver_roundabout
            null -> R.string.nav_maneuver_arrive
        },
    )
}
