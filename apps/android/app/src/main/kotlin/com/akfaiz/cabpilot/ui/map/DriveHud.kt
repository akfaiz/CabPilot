package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.CARD_SHARE
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.JobCard
import com.akfaiz.cabpilot.ui.components.OverlayLook
import com.akfaiz.cabpilot.ui.components.JoinedFigures
import com.akfaiz.cabpilot.ui.components.LocalOverlayLook
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.LowFuelPill
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RestPill
import com.akfaiz.cabpilot.ui.components.TruckCard
import com.akfaiz.cabpilot.ui.components.TruckPills
import com.akfaiz.cabpilot.ui.components.overlayLook

/** Between two things that float above one another. */
private val CornerGap = 12.dp

/** The least width the readings are left with beside the cards: the speed and the fuel at their smallest. */
private val ReadingsRoom = 135.dp

/** With this many other figures and pictures in its row, or fewer, there is room for the time of the job. */
private const val MostByJob = 2

/** The dials and figures of a narrow screen are this share of their usual size, as the cards around them are small too. */
private const val NARROW_READINGS = 0.7f

/** The panel and the display are lower than the rings and dials, so they can stay a little larger. */
private const val NARROW_PANEL = 0.75f

/** The height a small card has beside the speed on a narrow screen: over the smaller rings, and over the smaller dials. */
private val RingHeadroom = 21.dp

private val DialHeadroom = 40.dp

/** What the turn card needs beside the cards to keep its usual size. */
private val TurnRoom = 260.dp

/**
 * What floats in the four corners of a wide screen, the middle being the map's. The bottom corners are measured first,
 * so they are always whole, and each top corner gets the height that its own side leaves: tall cards on the right take
 * nothing from the turn on the left. The bottom ones keep out of the [clear] dp on the right, where a panel stands.
 * Where the top left would reach over the cards it stays beside them, if the turn has room there and it stands in a
 * column ([leftInColumn]): above them it would lose the height for what is under the turn.
 */
@Composable
fun MapCorners(
    clear: Dp,
    leftInColumn: Boolean,
    topLeft: @Composable () -> Unit,
    topRight: @Composable () -> Unit,
    readings: @Composable () -> Unit,
    cards: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    Layout(
        contents = listOf({ Box { topLeft() } }, { Box(propagateMinConstraints = true) { topRight() } }, { Box { readings() } }, { Box { cards() } }),
        modifier = modifier,
    ) { (topLeftPart, topRightPart, readingsPart, cardsPart), constraints ->
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val gap = CornerGap.roundToPx()
        val free = (width - clear.roundToPx()).coerceAtLeast(0)
        val cardsPlaced = cardsPart.single().measure(Constraints(maxWidth = (free - gap - ReadingsRoom.roundToPx()).coerceAtLeast(0), maxHeight = height))
        val readingsPlaced = readingsPart.single().measure(Constraints(maxWidth = (free - gap - cardsPlaced.width).coerceAtLeast(0), maxHeight = height))
        fun above(taken: Int) = if (taken == 0) height else (height - taken - gap).coerceAtLeast(0)
        val rightHeight = above(cardsPlaced.height)
        val rightPlaced = topRightPart.single().measure(Constraints(maxWidth = width, minHeight = rightHeight, maxHeight = rightHeight))
        val leftFree = (width - rightPlaced.width - gap).coerceAtLeast(0)
        val besideCards = free - cardsPlaced.width - gap
        val leftWidth = if (leftInColumn && besideCards >= TurnRoom.roundToPx()) minOf(leftFree, besideCards) else leftFree
        // Where the left one still reaches over the cards, it stays above them as well.
        val under = if (leftWidth > free - cardsPlaced.width) maxOf(readingsPlaced.height, cardsPlaced.height) else readingsPlaced.height
        val leftPlaced = topLeftPart.single().measure(Constraints(maxWidth = leftWidth, maxHeight = above(under)))
        layout(width, height) {
            leftPlaced.place(0, 0)
            rightPlaced.place(width - rightPlaced.width, 0)
            readingsPlaced.place(0, height - readingsPlaced.height)
            cardsPlaced.place(free - cardsPlaced.width, height - cardsPlaced.height)
        }
    }
}

/**
 * The bottom right corner of a wide screen: low fuel, the truck's cards and the time left to the break and to the sleep, over the job and the arrival.
 * On a [short] screen, a phone on its side, they are drawn small and share a row where it is wide enough, as figures
 * without words. [besidePanel] they keep narrower, for the readings to keep their size.
 * [onJobPlaced] is told where the job's card is, null once there is none, and [arrival] on the arrival.
 */
@Composable
fun HudCards(
    readings: Readings,
    layout: MapLayout,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    onTrip: () -> Unit,
    onRest: () -> Unit,
    onFuel: () -> Unit,
    onTruck: (TruckCard) -> Unit,
    short: Boolean,
    low: Boolean,
    besidePanel: Boolean,
    modifier: Modifier = Modifier,
    onJobPlaced: (IntRect?) -> Unit = {},
    arrival: Modifier = Modifier,
) {
    val small = short || layout == MapLayout.MINIMALIST
    CompositionLocalProvider(LocalSmallOverlay provides small) {
        HudScale(if (small) 1f else CARD_SHARE) {
            Column(modifier, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(if (short) 8.dp else 10.dp)) {
                val text = LocalDensity.current.fontScale
                // Under many of these, or on a [low] screen any, the job's card would push the buttons at the top away: it is a figure among them then.
                val warned = listOf(readings.showsLowFuel, readings.showsLamps, readings.showsDamage).count { it }
                val jobCard = !short && readings.showsJob && warned < if (low) 1 else 3
                if (short) {
                    Pills(Modifier.widthIn(max = if (besidePanel) 230.dp * text else 340.dp)) {
                        LowFuelPill(readings, fresh, onFuel, brief = true)
                        // The time left to deliver it, where that takes no second row.
                        TruckPills(readings, fresh, onTruck, jobTime = !besidePanel && text <= 1.3f && readings.figuresByJob + (if (readings.showsLowFuel) 1 else 0) <= MostByJob)
                        RestPill(readings, fresh, onRest, brief = true)
                    }
                } else {
                    LowFuelPill(readings, fresh, onFuel)
                    // Room for two with labels side by side; the panel's have wider margins.
                    val widest = when (overlayLook(layout)) {
                        OverlayLook.PLAIN, OverlayLook.CLASSIC, OverlayLook.RETRO, OverlayLook.SIGN, OverlayLook.VFD, OverlayLook.COCKPIT -> 280.dp
                        OverlayLook.ROUND, OverlayLook.LCD -> 304.dp
                        OverlayLook.PANEL -> 324.dp
                    }
                    Pills(Modifier.widthIn(max = widest * text)) {
                        TruckPills(readings, fresh, onTruck, cards = TruckCard.entries.filter { it != TruckCard.JOB || !jobCard }, jobTime = true)
                        RestPill(readings, fresh, onRest)
                    }
                }
                if (route != null || jobCard) {
                    // The next stop's name, its distance and the number of those after it share a line.
                    val most = if (route?.nextStop != null && !besidePanel) 304.dp else 280.dp
                    // The job and the way to it, one as wide as the other.
                    Column(Modifier.widthIn(min = if (small) 180.dp else 236.dp, max = most).width(IntrinsicSize.Max), verticalArrangement = Arrangement.spacedBy(if (short) 8.dp else 10.dp)) {
                        if (jobCard) {
                            DisposableEffect(Unit) { onDispose { onJobPlaced(null) } }
                            JobCard(readings, fresh, { onTruck(TruckCard.JOB) }, Modifier.onPlaceInRoot(onJobPlaced).fillMaxWidth())
                        }
                        if (route != null) ArrivalCard(route, fresh, onClear, onTrip, arrival.fillMaxWidth(), brief = besidePanel)
                    }
                }
            }
        }
    }
}

/**
 * What floats along the bottom of a narrow screen: the warnings, the readings, and the arrival over the whole width, as a strip of two lines.
 * On a [short] screen low fuel joins the times left where those are one figure at most, and they and the arrival are drawn small. Where large text leaves a short screen all but no
 * room ([tight]), the truck's cards shrink to their pictures and stand beside the speed's signs, taking no row of their
 * own. [gauges] goes on the readings and [arrival] on the arrival.
 */
@Composable
fun NarrowHud(
    readings: Readings,
    layout: MapLayout,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    onTrip: () -> Unit,
    onRest: () -> Unit,
    onFuel: () -> Unit,
    onTruck: (TruckCard) -> Unit,
    short: Boolean,
    tight: Boolean,
    modifier: Modifier = Modifier,
    gauges: Modifier = Modifier,
    arrival: Modifier = Modifier,
) {
    HudScale {
        Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val small = short || LocalSmallOverlay.current
            // Only the speed stands high enough for something beside it: the ring by itself, and the dial under its sign.
            val roomBeside = readings.shows(TelemetryWidget.SPEED) && (layout == MapLayout.DIGITAL || layout == MapLayout.CLASSIC && readings.shows(TelemetryWidget.SPEED_LIMIT))
            val inCorner = tight && roomBeside
            if (!short) LowFuelPill(readings, fresh, onFuel)
            val warnings: @Composable () -> Unit = {
                CompositionLocalProvider(LocalSmallOverlay provides small) {
                    Pills {
                        // Three would take a second row, and with it the turn card's room: the fuel reading is red already.
                        val withFuel = short && readings.showsLowFuel && (layout == MapLayout.MINIMALIST || readings.restFigures < 2)
                        val brief = readings.restFigures + (if (withFuel) 1 else 0) > 1
                        if (withFuel) LowFuelPill(readings, fresh, onFuel, brief)
                        if (!inCorner) TruckPills(readings, fresh, onTruck, tight = tight, jobTime = readings.figuresByJob + (if (withFuel) 1 else 0) <= MostByJob)
                        RestPill(readings, fresh, onRest, brief)
                    }
                }
            }
            val speedAlone = !readings.shows(TelemetryWidget.ENGINE) && !readings.shows(TelemetryWidget.FUEL)
            val headroom = if (layout == MapLayout.DIGITAL && !speedAlone) RingHeadroom else DialHeadroom
            // The dial's sign stands at one shoulder and the set speed at the other, and takes its width from them too.
            val taken = if (layout == MapLayout.DIGITAL) 126.dp else if (readings.showsCruise) 160.dp else 58.dp
            val corner: @Composable () -> Unit = {
                if (inCorner) CompositionLocalProvider(LocalSmallOverlay provides true) { Pills { TruckPills(readings, fresh, onTruck, tight = true) } }
            }
            RestOverReadings(roomBeside, taken, headroom, warnings, corner, { GaugeCluster(readings, layout, fresh, onFuel, Modifier.fillMaxWidth(), gauges, share = if (!small) 1f else if (overlayLook(layout).joined) NARROW_PANEL else NARROW_READINGS) })
            if (route != null) CompositionLocalProvider(LocalSmallOverlay provides small) { ArrivalCard(route, fresh, onClear, onTrip, arrival.fillMaxWidth(), strip = true) }
        }
    }
}

/** Small cards side by side, at the right; those a row has no room for go to the next. In the panel and the LCD layout they are one card. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Pills(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    if (LocalOverlayLook.current.joined) return JoinedFigures(modifier, content)
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
}

/**
 * The times left over the right of the readings. The speed stands higher than the others, so there is room for them beside it
 * ([roomBeside]), past the [taken] width; where they need more than one row of that, and where nothing stands higher, they
 * stand above. They reach higher than the speed by what they need over the [headroom] above the others. What is in the
 * [corner] stands at the right, level with the top of the speed, and then the times stand above.
 */
@Composable
private fun RestOverReadings(roomBeside: Boolean, taken: Dp, headroom: Dp, rest: @Composable () -> Unit, corner: @Composable () -> Unit, readings: @Composable () -> Unit) {
    Layout(contents = listOf({ Box { rest() } }, { Box { corner() } }, { Box { readings() } })) { (restPart, cornerPart, readingsPart), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val below = readingsPart.single().measure(loose)
        val pill = restPart.single().measure(loose)
        val sharing = cornerPart.single().measure(loose)
        val left = (taken * fontScale.coerceAtMost(1.3f)).roundToPx()
        val beside = roomBeside && sharing.width == 0 && pill.width <= constraints.maxWidth - left && pill.height <= (DialHeadroom * fontScale).roundToPx()
        val top = when {
            pill.width == 0 -> 0
            beside -> (pill.height - (headroom * fontScale.coerceAtMost(1.3f)).roundToPx()).coerceAtLeast(0)
            below.height == 0 -> pill.height
            else -> pill.height + 10.dp.roundToPx()
        }
        layout(constraints.maxWidth, top + below.height) {
            below.place(0, top)
            pill.place(constraints.maxWidth - pill.width, 0)
            sharing.place(constraints.maxWidth - sharing.width, top)
        }
    }
}
