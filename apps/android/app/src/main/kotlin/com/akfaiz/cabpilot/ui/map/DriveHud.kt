package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.LowFuelPill
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RestPills
import com.akfaiz.cabpilot.ui.components.RestTimes
import com.akfaiz.cabpilot.ui.components.TruckCard
import com.akfaiz.cabpilot.ui.components.TruckPills

/** Between two things that float above one another. */
private val CornerGap = 12.dp

/** The least width the readings are left with beside the cards: the speed and the fuel at their smallest. */
private val ReadingsRoom = 135.dp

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
 * The bottom right corner of a wide screen: low fuel, and the time left to the break and to the sleep, over the arrival.
 * On a [short] screen, a phone on its side, they are drawn small and the three share a row where it is wide enough, as
 * figures without words. [besidePanel] they keep narrower, for the readings to keep their size.
 * [arrival] goes on the arrival.
 */
@Composable
fun HudCards(
    readings: Readings,
    layout: MapLayout,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    onTrip: () -> Unit,
    onRest: (RestTimes) -> Unit,
    onFuel: () -> Unit,
    onTruck: (TruckCard) -> Unit,
    short: Boolean,
    besidePanel: Boolean,
    modifier: Modifier = Modifier,
    arrival: Modifier = Modifier,
) {
    val small = short || layout == MapLayout.MINIMALIST
    CompositionLocalProvider(LocalSmallOverlay provides small) {
        HudScale {
            Column(modifier, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(if (short) 8.dp else 10.dp)) {
                val text = LocalDensity.current.fontScale
                if (short) {
                    Pills(Modifier.widthIn(max = if (besidePanel) 230.dp * text else 340.dp)) {
                        LowFuelPill(readings, fresh, onFuel, brief = true)
                        TruckPills(readings, fresh, onTruck, brief = true)
                        RestPills(readings, fresh, onRest, brief = true)
                    }
                } else {
                    LowFuelPill(readings, fresh, onFuel)
                    Pills(Modifier.widthIn(max = 280.dp * text)) { TruckPills(readings, fresh, onTruck) }
                    Pills(Modifier.widthIn(max = 280.dp * text)) { RestPills(readings, fresh, onRest) }
                }
                if (route != null) {
                    // The next stop's name, its distance and the number of those after it share a line.
                    val most = if (route.nextStop != null && !besidePanel) 304.dp else 280.dp
                    ArrivalCard(route, fresh, onClear, onTrip, arrival.widthIn(min = if (small) 180.dp else 236.dp, max = most), brief = besidePanel)
                }
            }
        }
    }
}

/**
 * What floats along the bottom of a narrow screen: the warnings, the readings, and the arrival over the whole width.
 * Two cards of time left stand beside each other without words. On a [short] screen low fuel joins them where they
 * take one card at most, and they and the arrival are drawn small. Where large text leaves a short screen all but no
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
    onRest: (RestTimes) -> Unit,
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
            // Only the speed under its sign stands high enough for something beside it.
            val roomBeside = layout != MapLayout.MINIMALIST && readings.shows(TelemetryWidget.SPEED) && readings.shows(TelemetryWidget.SPEED_LIMIT)
            val inCorner = tight && roomBeside
            if (!short) LowFuelPill(readings, fresh, onFuel)
            val warnings: @Composable () -> Unit = {
                CompositionLocalProvider(LocalSmallOverlay provides small) {
                    Pills {
                        // Three would take a second row, and with it the turn card's room: the fuel reading is red already.
                        val withFuel = short && readings.showsLowFuel && (layout == MapLayout.MINIMALIST || readings.restCards < 2)
                        val brief = readings.restCards + (if (withFuel) 1 else 0) > 1
                        if (withFuel) LowFuelPill(readings, fresh, onFuel, brief)
                        if (!inCorner) TruckPills(readings, fresh, onTruck, brief = true, tight = tight)
                        RestPills(readings, fresh, onRest, brief)
                    }
                }
            }
            val gearAbove = layout == MapLayout.DIGITAL && readings.shows(TelemetryWidget.ENGINE) && readings.shows(TelemetryWidget.GEAR)
            // The set speed stands at the speed's other shoulder, and takes its width from them too.
            val corner: @Composable () -> Unit = {
                if (inCorner) CompositionLocalProvider(LocalSmallOverlay provides true) { Pills { TruckPills(readings, fresh, onTruck, tight = true) } }
            }
            RestOverReadings(roomBeside, gearAbove, readings.showsCruise, warnings, corner, { GaugeCluster(readings, layout, fresh, onFuel, Modifier.fillMaxWidth(), gauges) })
            if (route != null) CompositionLocalProvider(LocalSmallOverlay provides small) { ArrivalCard(route, fresh, onClear, onTrip, arrival.fillMaxWidth()) }
        }
    }
}

/** Small cards side by side, at the right; those a row has no room for go to the next. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Pills(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
}

/**
 * The times left over the right of the readings. The speed stands higher than the others, so there is room for them beside the
 * limit's sign ([roomBeside]); where they need more than one row of that, and where nothing stands higher, they stand above.
 * With the [gearAbove] the engine's figure they reach a little higher. What is in the [corner] stands at the right,
 * level with the signs, and then the times stand above.
 */
@Composable
private fun RestOverReadings(roomBeside: Boolean, gearAbove: Boolean, cruise: Boolean, rest: @Composable () -> Unit, corner: @Composable () -> Unit, readings: @Composable () -> Unit) {
    Layout(contents = listOf({ Box { rest() } }, { Box { corner() } }, { Box { readings() } })) { (restPart, cornerPart, readingsPart), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val below = readingsPart.single().measure(loose)
        val pill = restPart.single().measure(loose)
        val sharing = cornerPart.single().measure(loose)
        val sign = (50.dp * fontScale.coerceAtMost(1.3f) + 8.dp).roundToPx()
        val taken = if (cruise) (160.dp * fontScale.coerceAtMost(1.3f)).roundToPx() else sign
        val beside = roomBeside && sharing.width == 0 && pill.width <= constraints.maxWidth - taken && pill.height <= (46.dp * fontScale).roundToPx()
        // The gear over the engine's figure takes some of the room beside the sign, which is given back.
        val gear = if (gearAbove) (16.dp * fontScale).roundToPx() else 0
        val top = when {
            pill.width == 0 -> 0
            beside -> gear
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
