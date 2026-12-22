package com.akfaiz.cabpilot.ui.components

import android.text.format.DateFormat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.guidance.Guidance
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.duration
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import java.util.Date

/** What the bar shows, already in the driver's units. */
data class Readings(
    val speed: String,
    /** Null when the game reports no limit. */
    val speedLimit: String?,
    val gear: String,
    /** The share of the tank that is full, or liters while the tank size is not known. */
    val fuel: String,
    /** How far the fuel goes, as the game estimates it; null when it does not say. */
    val fuelRangeKm: Int?,
    /** The game's low fuel warning is lit. */
    val lowFuel: Boolean,
    /** In-game minutes until the driver has to sleep; null when the game does not say, and nothing is shown. */
    val sleepMinutes: Int?,
    /** In-game minutes until the next mandatory break; null likewise. */
    val breakMinutes: Int?,
    /** The truck is faster than the road allows. */
    val overLimit: Boolean = false,
) {
    /** Only the rest that comes first is shown: 1 when the game tells either, else 0. */
    val restGauges: Int get() = if (sleepMinutes == null && breakMinutes == null) 0 else 1
}

/** The narrowest bar laid out in one row, whatever it shows. */
private val WideBar = 600.dp
/** The narrowest bar with the speed and gauges in one row, and the arrival under them. */
private val MidBar = 440.dp
/** What the speed and its sign, each gauge and the arrival need side by side. */
private val SpeedWidth = 180.dp
private val GaugeWidth = 88.dp
private val ArrivalWidth = 300.dp
/** In one row a time left ("10h 59m") needs more room than the other values. */
private const val RestShare = 1.3f
/** Gear and fuel. */
private const val TRUCK_GAUGES = 2

/** Where the route leads: its own label, or what kind of destination it is. */
@Composable
private fun placeWords(route: RouteOnMap): String = route.label ?: stringResource(
    when (route.source) {
        DestinationSource.JOB -> R.string.nav_title_job
        DestinationSource.USER -> R.string.nav_title_user
        else -> R.string.nav_title_unknown
    },
)

/** The next maneuver: its arrow, how far to it, and what to do there. */
@Composable
fun TurnCard(turn: Guidance, route: RouteOnMap, modifier: Modifier = Modifier, fresh: Boolean = true) {
    // Its width is its room, up to 440 dp; where that is under 260 dp the card shrinks to fit and draws smaller.
    BoxWithConstraints(modifier.widthIn(max = 440.dp)) {
        val compact = maxWidth < 260.dp
        // The figures are old once the PC has gone quiet: dimmed as the bar's are, never as if they were current.
        val visibility by animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "turnCardFresh")
        Surface(
            shape = OverlayShape,
            color = MaterialTheme.colorScheme.surface,
            shadowElevation = 6.dp,
            modifier = Modifier.widthIn(min = minOf(260.dp, maxWidth)).semantics(mergeDescendants = true) {},
        ) {
            Row(
                Modifier.padding(if (compact) 12.dp else 16.dp).alpha(visibility),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(if (compact) 10.dp else 16.dp),
            ) {
                ManeuverGlyph(turn.turn, turn.exit, MaterialTheme.colorScheme.onSurface, if (compact) 44.dp else 56.dp)
                // There, with no turn left to take: a distance would only contradict it.
                if (route.arrived && turn.turn == null) {
                    Text(stringResource(R.string.nav_arrived), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold, maxLines = 2)
                } else Column {
                    // Never wrapped or cut: "13" for 130 m would be wrong, and the unit is part of the figure.
                    Text(
                        distanceWords(turn.distanceToManeuverM.toFloat()),
                        fontSize = if (compact) 34.sp else 40.sp,
                        lineHeight = if (compact) 38.sp else 44.sp,
                        fontWeight = FontWeight.Bold,
                        style = TabularNumbers,
                        maxLines = 1,
                        softWrap = false,
                    )
                    // Only what to do. Where the route ends is said with the arrival, not as if it were this exit's sign.
                    Text(maneuverWords(turn.turn, turn.exit), style = if (compact) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/**
 * The bar across the bottom of the map: speed and the limit, gear, engine speed, fuel and, on a route, when and
 * how far. Old values are dimmed so a frozen number never looks current; the card itself stays solid.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TelemetryBar(
    readings: Readings,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: () -> Unit,
    modifier: Modifier = Modifier,
    /** Whether the PC can be asked to forget a chosen point. */
    canClear: Boolean = true,
) {
    // Old progress stays, dimmed: without it the arrival would jump back to the whole planned route.
    var lastLive by remember { mutableStateOf<RouteOnMap?>(null) }
    if (fresh || route == null) lastLive = route
    val arrival = if (fresh) route else lastLive ?: route
    val clear = onClear.takeIf { canClear }
    val visibility by animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "telemetryFresh")
    // Without an arrival the figures do not fill a wide screen: the bar ends where they do and leaves the map the rest.
    val widest = if (route == null) Modifier.widthIn(max = (WideBar + 32.dp) * maxOf(1f, LocalDensity.current.fontScale)) else Modifier
    Surface(shape = OverlayShape, color = MaterialTheme.colorScheme.surface, shadowElevation = 8.dp, modifier = modifier.then(widest).fillMaxWidth()) {
        BoxWithConstraints(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            val gauges = TRUCK_GAUGES + readings.restGauges
            val gaugesWidth = SpeedWidth + GaugeWidth * gauges
            val needed = gaugesWidth + if (route != null) ArrivalWidth else 0.dp
            if (maxWidth >= maxOf(WideBar, needed)) {
                // The large figures of all three parts stand on one line.
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Speed(readings, Modifier.weight(1.2f).alignByBaseline().alpha(visibility))
                    Divider()
                    Row(Modifier.weight(0.85f * gauges).alignByBaseline().alpha(visibility)) {
                        TruckGauges(readings) { share -> Modifier.weight(share) }
                        RestGauge(readings, RestShare) { share -> Modifier.weight(share) }
                    }
                    if (route != null) {
                        Divider()
                        Arrival(arrival!!, clear, Modifier.width(ArrivalWidth).alignByBaseline().alpha(visibility))
                    }
                }
            } else if (maxWidth >= maxOf(MidBar, gaugesWidth)) {
                // Beside the map's panel: the figures on one line, the arrival under them.
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Speed(readings, Modifier.weight(1.2f).alignByBaseline().alpha(visibility))
                        Divider()
                        Row(Modifier.weight(0.85f * gauges).alignByBaseline().alpha(visibility)) {
                            TruckGauges(readings) { share -> Modifier.weight(share) }
                            RestGauge(readings, RestShare) { share -> Modifier.weight(share) }
                        }
                    }
                    if (route != null) {
                        HorizontalDivider()
                        Arrival(arrival!!, clear, Modifier.fillMaxWidth().alpha(visibility))
                    }
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    // At a large text size the speed leads the gauges' flow, so the bar stays short over the map.
                    val largeText = LocalDensity.current.fontScale > 1.2f
                    if (!largeText) Speed(readings, Modifier.alpha(visibility))
                    // Side by side while they fit, then onto a new line: no label touches the next, and none is cut at
                    // a large text size.
                    FlowRow(
                        Modifier.alpha(visibility),
                        horizontalArrangement = Arrangement.spacedBy(20.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (largeText) Speed(readings, Modifier)
                        TruckGauges(readings) { Modifier }
                        RestGauge(readings, RestShare) { Modifier }
                    }
                    if (route != null) {
                        HorizontalDivider()
                        Arrival(arrival!!, clear, Modifier.fillMaxWidth().alpha(visibility))
                    }
                }
            }
        }
    }
}

@Composable
private fun Divider() {
    VerticalDivider(Modifier.height(56.dp).padding(horizontal = 12.dp))
}

/** The speed, large, with the road's limit beside it as its sign. Over the limit it turns red and says so. */
@Composable
private fun Speed(readings: Readings, modifier: Modifier) {
    val unit = stringResource(if (readings.overLimit) R.string.unit_over_limit else R.string.unit_kmh)
    val description = stringResource(if (readings.overLimit) R.string.map_speed_over_description else R.string.map_speed_description, readings.speed)
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.widthIn(min = 100.dp).semantics(mergeDescendants = true) { contentDescription = description }) {
            Text(
                readings.speed,
                fontSize = 52.sp,
                lineHeight = 56.sp,
                fontWeight = FontWeight.Bold,
                style = TabularNumbers,
                color = if (readings.overLimit) StatusColors.problem else Color.Unspecified,
                maxLines = 1,
                softWrap = false,
            )
            Text(unit, style = MaterialTheme.typography.titleSmall, color = if (readings.overLimit) StatusColors.problem else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        readings.speedLimit?.let { LimitSign(it) }
    }
}

/** A road sign: a red ring around the number, black on white in either theme, as on the road. */
@Composable
private fun LimitSign(limit: String) {
    val description = stringResource(R.string.speed_limit_description, limit)
    // The number is painted, not laid out as text, so the speed alone decides the line the bar's figures stand on.
    val measurer = rememberTextMeasurer()
    val style = TabularNumbers.copy(fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFF141414))
    Canvas(
        Modifier.size(52.dp).background(Color.White, CircleShape).border(4.dp, Color(0xFFD64541), CircleShape)
            .semantics { contentDescription = description },
    ) {
        val number = measurer.measure(limit, style, maxLines = 1)
        drawText(number, topLeft = Offset((size.width - number.size.width) / 2f, (size.height - number.size.height) / 2f))
    }
}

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

/** [slot] says how much room a gauge takes: a share of a row, or none to be as wide as its words. */
@Composable
private fun TruckGauges(readings: Readings, slot: (Float) -> Modifier) {
    Gauge(readings.gear, stringResource(R.string.unit_gear), modifier = slot(1f))
    val fuel = stringResource(if (readings.lowFuel) R.string.unit_fuel_low else R.string.unit_fuel)
    val range = readings.fuelRangeKm?.let { stringResource(R.string.nav_distance_km, "%,d".format(it)).replace(' ', '\u00A0') }
    Gauge(
        readings.fuel,
        // The warning is long enough to wrap, so its range gets a line of its own rather than breaking mid-phrase.
        if (range == null) fuel else stringResource(if (readings.lowFuel) R.string.fuel_label_range_low else R.string.fuel_label_range, fuel, range),
        // Said in words as well ("Low fuel"), so the color is never the only signal.
        alert = readings.lowFuel,
        modifier = slot(1f),
    )
}

/** The time to sleep or to the next mandatory break, whichever comes first, of those the game tells. */
@Composable
private fun RestGauge(readings: Readings, share: Float, slot: (Float) -> Modifier) {
    if (Display.breakComesFirst(readings.sleepMinutes, readings.breakMinutes)) {
        readings.breakMinutes?.let { CountdownGauge(it, R.string.unit_break, R.string.unit_break_due, slot(share)) }
    } else {
        readings.sleepMinutes?.let { CountdownGauge(it, R.string.unit_sleep, R.string.unit_sleep_due, slot(share)) }
    }
}

/** A time left, in game time. Within the last hour it turns red and its words say so. */
@Composable
private fun CountdownGauge(minutes: Int, label: Int, dueLabel: Int, modifier: Modifier) {
    val due = Display.restIsDue(minutes)
    // The game does not say what it sends once the time is up, so anything at or under zero reads "Now".
    val value = when {
        minutes <= 0 -> stringResource(R.string.rest_now)
        minutes < 60 -> stringResource(R.string.nav_time_min, minutes)
        else -> stringResource(R.string.rest_time, minutes / 60, minutes % 60)
    }
    Gauge(value, stringResource(if (due) dueLabel else label), alert = due, modifier = modifier)
}

@Composable
private fun Gauge(value: String, label: String, modifier: Modifier, alert: Boolean = false) {
    Column(modifier.padding(end = 6.dp).semantics(mergeDescendants = true) {}) {
        Text(
            value,
            fontSize = 24.sp,
            lineHeight = 28.sp,
            fontWeight = FontWeight.SemiBold,
            style = TabularNumbers,
            color = if (alert) StatusColors.problem else Color.Unspecified,
            maxLines = 1,
            softWrap = false,
        )
        Text(
            label,
            style = MaterialTheme.typography.titleSmall,
            color = if (alert) StatusColors.problem else MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 3,
        )
    }
}

/**
 * When the truck gets there, and how far that is. The time of arrival is worked out from the PC's own route. How far
 * and how long are the game's own figures to the job's destination, the time said to be game time; without them (a
 * chosen point, or near the end) they are the PC's route's. Before the truck's progress is known the planned ones
 * stand, said so. There, it says only that and where. A point the player chose can be cleared.
 */
@Composable
private fun Arrival(route: RouteOnMap, onClear: (() -> Unit)?, modifier: Modifier) {
    val progress = route.progress
    val distance = progress?.remainingDistanceM ?: route.lengthM
    val time = progress?.remainingTimeS ?: route.timeS
    val arrives = time?.let { DateFormat.getTimeFormat(LocalContext.current).format(Date(System.currentTimeMillis() + (it * 1000).toLong())) }
    // How far and how long, as the truck's own dashboard counts them where it can.
    val game = route.panelGame
    val far = (game?.distanceM ?: distance)?.let { distanceWords(it) }
    val long = game?.let { stringResource(R.string.nav_game_time, durationWords(it.timeS)) } ?: time?.let { durationWords(it) }
    val line = when {
        route.arrived -> null
        route.offRoute -> stringResource(R.string.nav_off_route)
        far != null && long != null -> stringResource(R.string.nav_summary, far, long)
        else -> null
    }
    val place = placeWords(route)
    // The numbers first: a long place name is what gets cut off.
    val summary = when {
        line == null -> place
        route.offRoute -> line
        else -> stringResource(R.string.nav_summary, line, place)
    }
    val description = if (!route.arrived && far != null && long != null) {
        stringResource(R.string.nav_summary_description, place, far, long)
    } else {
        place
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) { contentDescription = description }) {
            if (route.arrived) {
                Text(stringResource(R.string.nav_arrived), fontSize = 24.sp, lineHeight = 30.sp, fontWeight = FontWeight.SemiBold, maxLines = 2)
            } else Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(arrives ?: "–", fontSize = 26.sp, lineHeight = 32.sp, fontWeight = FontWeight.SemiBold, style = TabularNumbers, maxLines = 1, modifier = Modifier.alignByBaseline())
                Text(
                    stringResource(if (progress == null) R.string.nav_planned else R.string.nav_eta),
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    modifier = Modifier.alignByBaseline(),
                )
            }
            Text(summary, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (route.source == DestinationSource.USER && onClear != null) {
            Box(Modifier.width(8.dp))
            val words = stringResource(R.string.nav_clear_description)
            OverlayButton(words, onClear, elevated = false) { tint -> CloseGlyph(tint) }
        }
    }
}

@Composable
internal fun distanceWords(meters: Float): String {
    val text = Display.distance(meters)
    return stringResource(if (text.kilometres) R.string.nav_distance_km else R.string.nav_distance_m, text.value)
}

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
            Turn.KEEP_LEFT -> R.string.nav_maneuver_keep_left
            Turn.KEEP_RIGHT -> R.string.nav_maneuver_keep_right
            Turn.ROUNDABOUT -> R.string.nav_maneuver_roundabout
            null -> R.string.nav_maneuver_arrive
        },
    )
}
