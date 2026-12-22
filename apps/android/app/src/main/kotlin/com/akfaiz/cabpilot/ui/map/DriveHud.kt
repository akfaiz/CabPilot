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
import com.akfaiz.cabpilot.ui.components.BreakPill
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.LowFuelPill
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.SleepPill

/** Between two things that float above one another. */
private val CornerGap = 12.dp

/** The least width the readings are left with beside the cards: the speed and the fuel at their smallest. */
private val ReadingsRoom = 135.dp

/**
 * What floats in the four corners of a wide screen, the middle being the map's. The bottom corners are measured first,
 * so they are always whole, and each top corner gets the height that its own side leaves: tall cards on the right take
 * nothing from the turn on the left. The bottom ones keep out of the [clear] dp on the right, where a panel stands.
 */
@Composable
fun MapCorners(
    clear: Dp,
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
        val leftWidth = (width - rightPlaced.width - gap).coerceAtLeast(0)
        // Where the left one reaches over the cards, it stays above them as well.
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
 */
@Composable
fun HudCards(
    readings: Readings,
    layout: MapLayout,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    short: Boolean,
    besidePanel: Boolean,
    modifier: Modifier = Modifier,
) {
    val small = short || layout == MapLayout.MINIMALIST
    CompositionLocalProvider(LocalSmallOverlay provides small) {
        HudScale {
            Column(modifier, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(if (short) 8.dp else 10.dp)) {
                val text = LocalDensity.current.fontScale
                if (short) {
                    Pills(Modifier.widthIn(max = if (besidePanel) 230.dp * text else 340.dp)) {
                        LowFuelPill(readings, fresh, brief = true)
                        BreakPill(readings, fresh, brief = true)
                        SleepPill(readings, fresh, brief = true)
                    }
                } else {
                    LowFuelPill(readings, fresh)
                    Pills(Modifier.widthIn(max = 280.dp * text)) {
                        BreakPill(readings, fresh)
                        SleepPill(readings, fresh)
                    }
                }
                if (route != null) ArrivalCard(route, fresh, onClear, Modifier.widthIn(min = if (small) 150.dp else 190.dp, max = 280.dp))
            }
        }
    }
}

/**
 * What floats along the bottom of a narrow screen: the warnings, the readings, and the arrival over the whole width.
 * Two times left stand beside each other without words. On a [short] screen low fuel joins them where one of
 * them is not shown, and they and the arrival are drawn small. [gauges] goes on the readings.
 */
@Composable
fun NarrowHud(
    readings: Readings,
    layout: MapLayout,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    short: Boolean,
    modifier: Modifier = Modifier,
    gauges: Modifier = Modifier,
) {
    HudScale {
        Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val small = short || LocalSmallOverlay.current
            if (!short) LowFuelPill(readings, fresh)
            val warnings: @Composable () -> Unit = {
                CompositionLocalProvider(LocalSmallOverlay provides small) {
                    Pills {
                        // Three would take a second row, and with it the turn card's room: the fuel reading is red already.
                        val withFuel = short && readings.showsLowFuel && (layout == MapLayout.MINIMALIST || !readings.showsBreak || !readings.showsSleep)
                        val brief = listOf(withFuel, readings.showsBreak, readings.showsSleep).count { it } > 1
                        if (withFuel) LowFuelPill(readings, fresh, brief)
                        BreakPill(readings, fresh, brief)
                        SleepPill(readings, fresh, brief)
                    }
                }
            }
            // Only the speed under its sign stands high enough for that.
            val roomBeside = layout != MapLayout.MINIMALIST && readings.shows(TelemetryWidget.SPEED) && readings.shows(TelemetryWidget.SPEED_LIMIT)
            val gearAbove = layout == MapLayout.DIGITAL && readings.shows(TelemetryWidget.ENGINE) && readings.shows(TelemetryWidget.GEAR)
            RestOverReadings(roomBeside, gearAbove, warnings, { GaugeCluster(readings, layout, fresh, Modifier.fillMaxWidth(), gauges) })
            if (route != null) CompositionLocalProvider(LocalSmallOverlay provides small) { ArrivalCard(route, fresh, onClear, Modifier.fillMaxWidth()) }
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
 * With the [gearAbove] the engine's figure they reach a little higher.
 */
@Composable
private fun RestOverReadings(roomBeside: Boolean, gearAbove: Boolean, rest: @Composable () -> Unit, readings: @Composable () -> Unit) {
    Layout(contents = listOf({ Box { rest() } }, { Box { readings() } })) { (restPart, readingsPart), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val below = readingsPart.single().measure(loose)
        val pill = restPart.single().measure(loose)
        val sign = (50.dp * fontScale.coerceAtMost(1.3f) + 8.dp).roundToPx()
        val beside = roomBeside && pill.width <= constraints.maxWidth - sign && pill.height <= (46.dp * fontScale).roundToPx()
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
        }
    }
}
