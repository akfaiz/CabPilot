package com.akfaiz.cabpilot.ui.components

import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.CockpitWayColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers
import com.akfaiz.cabpilot.ui.theme.WithColors
import java.util.Date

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
 * When the truck gets there, and how far that is. The time of arrival is worked out from the PC's own route. How far
 * and how long are the game's own figures to the job's destination, the time said to be game time; without them (a
 * chosen point, or near the end) they are the PC's route's. A ferry or train is told apart from the road. Before the
 * truck's progress is known the planned ones stand, said so. There, it says only that and where. A point the player chose can be cleared, while the PC can be
 * asked to ([onClear] is null otherwise). While stops are to be made on the way, the next one stands first with how far it
 * is by the PC's route; [brief] leaves its name to its picture. The card says only how far the trip has come and what is
 * left of the way: a press ([onTrip]) tells of the times and the stops. As a [strip] it is low and as wide as its room, in
 * two lines: the place beside the time, and the way left beside the line of the trip. The next stop then stands in the place of
 * where the route ends. Beside the road signs the strip is a blue one itself: the place and how far, over the time of arrival and how long. On
 * black glass the time stands at the start in segments, and the trip is a line of blocks. In the cockpit the line has the way left and how long it takes under it.
 */
@Composable
fun ArrivalCard(route: RouteOnMap, fresh: Boolean, onClear: (() -> Unit)?, onTrip: () -> Unit, modifier: Modifier = Modifier, brief: Boolean = false, strip: Boolean = false) {
    val visibility = freshVisibility(fresh)

    val progress = route.progress
    val time = progress?.remainingTimeS ?: route.timeS
    val arrives = arrivalClock(route)
    // How far and how long, as the truck's own dashboard counts them where it can.
    val game = route.panelGame
    val far = route.wayLeft?.let { wayWords(it) }
    val long = game?.let { stringResource(R.string.nav_game_time, durationWords(it.timeS)) } ?: time?.let { durationWords(it) }
    val offRoute = if (route.offRoute && !route.arrived) stringResource(R.string.nav_off_route) else null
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
    val nextNamed = !brief && !(nextLong && (strip || LocalDensity.current.fontScale > 1.3f))
    val nextBelow = nextFar?.takeIf { nextLong && nextNamed }
    val nextBeside = when {
        nextBelow != null -> null
        nextLong -> wayWords(nextWay, brief = true)
        else -> nextFar
    }
    val nextWords = nextName?.let { name -> stringResource(R.string.nav_next_stop, nextFar?.let { stringResource(R.string.nav_summary, name, it) } ?: name) }
    val openTrip = onTrip.takeUnless { route.arrived }
    val share = route.tripShare.takeUnless { route.arrived }
    val done = share?.let { stringResource(R.string.trip_done_description, it.percent) }
    val description = listOfNotNull(nextWords, clock ?: stringResource(R.string.nav_arrived).takeIf { route.arrived }, offRoute, whole, done).joinToString()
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
    if (strip && LocalOverlayLook.current == OverlayLook.SIGN) {
        BlueSign(modifier) {
            Row(Modifier.pressable(openTrip), verticalAlignment = Alignment.CenterVertically) {
                val side = if (small) 9.dp else 15.dp
                Column(
                    Modifier.weight(1f).padding(start = side, end = if (clearing == null) side else 0.dp).padding(vertical = if (small) 4.dp else 9.dp).graphicsLayer { alpha = visibility.value }.describedButton(description, openTrip),
                    verticalArrangement = Arrangement.spacedBy(if (small) 0.dp else 3.dp),
                ) {
                    val way = route.wayLeft.takeIf { !route.arrived && offRoute == null }
                    val wayFigures: @Composable () -> Unit = { if (way != null) WayFigures(way, small, named = false) }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.weight(1f)) {
                            if (next != null) nextStop()
                            else Text(place, style = if (small) CabType.label else CabType.title.copy(fontWeight = FontWeight.Bold), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        // A ferry's figure beside the road's would leave the name nothing.
                        if (way?.crosses == false) wayFigures()
                    }
                    if (way?.crosses == true) wayFigures()
                    if (route.arrived) {
                        Text(stringResource(R.string.nav_arrived), style = CabType.label, maxLines = 1)
                    } else {
                        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                            Row(Modifier.alignByBaseline(), Arrangement.spacedBy(8.dp)) {
                                Box(Modifier.alignByBaseline()) { ClockFigure(arrives ?: "–", small) }
                                if (planned) Text(stringResource(R.string.nav_planned), Modifier.alignByBaseline(), style = CabType.caption, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            val left = (game?.timeS ?: time)?.takeUnless { planned }
                            if (left != null) Text(durationWords(left), Modifier.alignByBaseline(), style = TabularNumbers.copy(fontSize = if (small) 15.sp else 19.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold), maxLines = 1, softWrap = false)
                        }
                        if (offRoute != null) Text(offRoute, style = CabType.caption, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
                clear(Modifier)
            }
        }
        return
    }
    if (strip && LocalOverlayLook.current == OverlayLook.VFD) {
        Panel(modifier) {
            Row(Modifier.pressable(openTrip), verticalAlignment = Alignment.CenterVertically) {
                val side = if (small) 10.dp else 14.dp
                Row(
                    Modifier.weight(1f).padding(start = side, end = if (clearing == null) side else 0.dp).padding(vertical = if (small) 7.dp else 10.dp).graphicsLayer { alpha = visibility.value }.describedButton(description, openTrip),
                    Arrangement.spacedBy(if (small) 12.dp else 18.dp), Alignment.CenterVertically,
                ) {
                    if (route.arrived) Text(stringResource(R.string.nav_arrived), style = CabType.label, color = Cab.colors.accent, maxLines = 1)
                    else Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (planned) Text(stringResource(R.string.nav_planned), style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 1)
                        SegmentWords(arrives ?: "–", segmentHeight(if (small) 21.sp else 28.sp), VfdLit, VfdOff, places = 2, units = 0.5f, quiet = Cab.colors.ink)
                    }
                    Column(Modifier.weight(1f), Arrangement.spacedBy(if (small) 4.dp else 6.dp)) {
                        val way = route.wayLeft.takeIf { !route.arrived && offRoute == null }
                        val far: @Composable () -> Unit = { if (way != null) WayFigures(way, small, named = false) }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f)) {
                                if (next != null) nextStop()
                                else Text(place, style = if (small) CabType.caption else CabType.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            // A ferry's figure beside the road's would leave the name nothing.
                            if (way?.crosses == false) far()
                        }
                        if (way?.crosses == true) far()
                        if (offRoute != null) Text(offRoute, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        if (share != null) VfdTripLine(share)
                    }
                }
                clear(Modifier)
            }
        }
        return
    }
    if (strip && LocalOverlayLook.current == OverlayLook.COCKPIT) {
        WithColors(CockpitWayColors) {
            Panel(modifier) {
                Row(Modifier.pressable(openTrip), verticalAlignment = Alignment.CenterVertically) {
                    val side = if (small) 10.dp else 14.dp
                    Column(
                        Modifier.weight(1f).padding(start = side, end = if (clearing == null) side else 0.dp).padding(vertical = if (small) 4.dp else 8.dp).graphicsLayer { alpha = visibility.value }.describedButton(description, openTrip),
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            if (route.arrived) Text(stringResource(R.string.nav_arrived), Modifier.alignByBaseline(), style = CabType.label, maxLines = 1)
                            else Column(Modifier.alignBy(LastBaseline)) {
                                if (planned) Text(stringResource(R.string.nav_planned), style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 1)
                                ClockFigure(arrives ?: "–", small)
                            }
                            Box(Modifier.weight(1f).alignByBaseline(), contentAlignment = Alignment.CenterEnd) {
                                if (next != null) nextStop()
                                else Text(place, style = if (small) CabType.caption else CabType.note, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                        if (share != null) TripLine(share)
                        if (offRoute != null) {
                            Text(offRoute, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        } else if (!route.arrived) {
                            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                                Box(Modifier.weight(1f)) { route.wayLeft?.let { WayFigures(it, small, named = false) } }
                                val left = (game?.timeS ?: time)?.takeUnless { planned }
                                if (left != null) Text(durationWords(left), style = TabularNumbers.merge(if (small) CabType.caption else CabType.label), maxLines = 1, softWrap = false)
                            }
                        }
                    }
                    clear(Modifier)
                }
            }
        }
        return
    }
    if (strip) {
        CardFace(CabShapes.button, modifier) { frame ->
            Row(Modifier.pressable(openTrip), verticalAlignment = Alignment.CenterVertically) {
                val side = (if (small) 10.dp else 14.dp) - frame
                BoxWithConstraints(
                    // The clear button has room of its own around its cross.
                    Modifier.weight(1f).padding(start = side, end = if (clearing == null) side else 0.dp).padding(vertical = (if (small) 5.dp else 8.dp) - frame).graphicsLayer { alpha = visibility.value }.describedButton(description, openTrip),
                ) {
                    val way = route.wayLeft.takeIf { !route.arrived && offRoute == null }
                    // A ferry's figure beside the road's leaves the line too little of a narrow map.
                    val wayBeside = way?.crosses != true || maxWidth >= (if (small) 200.dp else 300.dp) * LocalDensity.current.fontScale
                    val mostWay = maxWidth * 0.65f
                    Column {
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            if (route.arrived) {
                                Text(stringResource(R.string.nav_arrived), Modifier.alignByBaseline(), style = CabType.label, maxLines = 1)
                            } else {
                                Column(Modifier.alignBy(LastBaseline)) {
                                    if (planned) Text(stringResource(R.string.nav_planned), style = CabType.note, color = Cab.colors.accent, maxLines = 1)
                                    ClockFigure(arrives ?: "–", small)
                                }
                            }
                            Box(Modifier.weight(1f).alignByBaseline()) {
                                if (next != null) nextStop()
                                else Text(place, style = if (small) CabType.caption else CabType.note, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (share != null) SharePercent(share.percent, small, Modifier.alignByBaseline())
                        }
                        if (offRoute != null) Text(offRoute, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        if (share != null || way != null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            if (share != null) TripLine(share, Modifier.weight(1f))
                            if (way != null && wayBeside) WayFigures(way, small, named = false, Modifier.widthIn(max = mostWay))
                        }
                        if (way != null && !wayBeside) WayFigures(way, small, named = false)
                    }
                }
                clear(Modifier)
            }
        }
        return
    }
    CardFace(if (small) CabShapes.button else CabShapes.card, modifier) { frame ->
        Row(Modifier.width(IntrinsicSize.Max).pressable(openTrip), verticalAlignment = Alignment.Top) {
            Column(
                // As wide as its widest line, which the trip's line then fills.
                Modifier.weight(1f)
                    .padding(start = (if (small) 12.dp else 16.dp) - frame, end = if (clearing != null) 0.dp else (if (small) 12.dp else 16.dp) - frame)
                    .padding(top = (if (small) 7.dp else 12.dp) - frame, bottom = (if (small) 8.dp else 13.dp) - frame)
                    .graphicsLayer { alpha = visibility.value }
                    .describedButton(description, openTrip),
                verticalArrangement = Arrangement.spacedBy(if (small) 2.dp else 4.dp),
            ) {
                nextStop()
                if (nextBelow != null) Text(nextBelow, style = if (small) CabType.caption else CabType.label, color = Cab.colors.accent, maxLines = 2)
                if (route.arrived) {
                    Text(stringResource(R.string.nav_arrived), style = CabType.title, maxLines = 2)
                    Text(place, style = lines, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
                } else {
                    if (planned) Text(stringResource(R.string.nav_planned), style = CabType.caption, color = Cab.colors.accent)
                    TripHead(arrives, share?.percent, place, small)
                    if (share != null) TripLine(share)
                    val way = route.wayLeft
                    if (route.offRoute) Text(stringResource(R.string.nav_off_route), style = lines, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    else if (way != null) WayFigures(way, small, named = false)
                }
            }
            clear(if (small) Modifier else Modifier.padding(top = 6.dp, end = 6.dp))
        }
    }
}

/**
 * The route the arrival and its details tell of. Old progress stays while nothing comes, to be dimmed: without it the
 * arrival would jump back to the whole planned route.
 */
@Composable
internal fun lastLive(current: RouteOnMap, fresh: Boolean): RouteOnMap {
    var last by remember { mutableStateOf(current) }
    if (fresh) last = current
    return if (fresh) current else last
}

/** When the truck gets there on the device's clock, by the PC's own route; null while that is not known. */
@Composable
internal fun arrivalClock(route: RouteOnMap): String? = (route.progress?.remainingTimeS ?: route.timeS)?.let {
    DateFormat.getTimeFormat(LocalContext.current).format(Date(System.currentTimeMillis() + (it * 1000).toLong()))
}

/** When the truck [arrives], how many [percent] of the trip are done, and under them the [place] it leads to. */
@Composable
internal fun TripHead(arrives: String?, percent: Int?, place: String, small: Boolean) {
    Column {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Figure(
                arrives ?: "–",
                TabularNumbers.copy(fontSize = if (small) 22.sp else 28.sp, lineHeight = if (small) 27.sp else 34.sp, fontWeight = FontWeight.Bold),
                Modifier.alignByBaseline(),
            )
            if (percent != null) SharePercent(percent, small, Modifier.alignByBaseline().padding(start = 12.dp))
        }
        // On a line of its own, as a long name is what gets cut off.
        Text(place, style = if (small) CabType.caption else CabType.note, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** How many [percent] of the trip are done. */
@Composable
private fun SharePercent(percent: Int, small: Boolean, modifier: Modifier) = Figure(
    stringResource(R.string.fuel_percent, percent),
    TabularNumbers.copy(fontSize = if (small) 15.sp else 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold),
    modifier,
    Cab.colors.accent,
)

/** A time of day in large figures, its AM or PM, where the device's clock ends with them, smaller. */
@Composable
private fun ClockFigure(time: String, small: Boolean) {
    val figures = time.trimEnd { !it.isDigit() }.ifEmpty { time }
    val half = time.removePrefix(figures).trim()
    Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        Figure(figures, TabularNumbers.copy(fontSize = if (small) 20.sp else 25.sp, lineHeight = if (small) 24.sp else 30.sp, fontWeight = FontWeight.Bold), Modifier.alignByBaseline())
        if (half.isNotEmpty()) Text(half, Modifier.alignByBaseline(), style = CabType.caption, maxLines = 1, softWrap = false)
    }
}
