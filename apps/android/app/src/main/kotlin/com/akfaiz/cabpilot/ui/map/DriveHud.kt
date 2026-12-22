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
import com.akfaiz.cabpilot.ui.components.RestPill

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
 * The bottom right corner of a wide screen: low fuel and the rest that comes first, over the arrival. On a [short]
 * screen, a phone on its side, they are drawn small and the two warnings share a row where it is wide enough, as red figures without words.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HudCards(readings: Readings, layout: MapLayout, fresh: Boolean, route: RouteOnMap?, onClear: (() -> Unit)?, short: Boolean, modifier: Modifier = Modifier) {
    val small = short || layout == MapLayout.MINIMALIST
    CompositionLocalProvider(LocalSmallOverlay provides small) {
        HudScale {
            Column(modifier, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(if (short) 8.dp else 10.dp)) {
                if (short) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        LowFuelPill(readings, fresh, brief = true)
                        RestPill(readings, fresh, brief = true)
                    }
                } else {
                    LowFuelPill(readings, fresh)
                    RestPill(readings, fresh)
                }
                if (route != null) ArrivalCard(route, fresh, onClear, Modifier.widthIn(min = if (small) 150.dp else 190.dp, max = 280.dp))
            }
        }
    }
}

/**
 * What floats along the bottom of a narrow screen: the warnings, the readings, and the arrival over the whole width.
 * On a [short] screen low fuel and the rest share one place, as small figures without words. [gauges] goes on the readings.
 */
@OptIn(ExperimentalLayoutApi::class)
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
            val together = short && readings.lowFuel && readings.shows(TelemetryWidget.FUEL) && readings.shows(TelemetryWidget.REST)
            if (!together) LowFuelPill(readings, fresh)
            val warnings: @Composable () -> Unit = {
                if (together) {
                    CompositionLocalProvider(LocalSmallOverlay provides true) {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            LowFuelPill(readings, fresh, brief = true)
                            RestPill(readings, fresh, brief = true)
                        }
                    }
                } else {
                    RestPill(readings, fresh)
                }
            }
            // Only the speed under its sign stands high enough for that.
            val roomBeside = layout != MapLayout.MINIMALIST && readings.shows(TelemetryWidget.SPEED) && readings.shows(TelemetryWidget.SPEED_LIMIT)
            val gearAbove = layout == MapLayout.DEFAULT && readings.shows(TelemetryWidget.ENGINE) && readings.shows(TelemetryWidget.GEAR)
            RestOverReadings(roomBeside, gearAbove, warnings, { GaugeCluster(readings, layout, fresh, Modifier.fillMaxWidth(), gauges) })
            if (route != null) ArrivalCard(route, fresh, onClear, Modifier.fillMaxWidth())
        }
    }
}

/**
 * The rest over the right of the readings. The speed stands higher than the others, so there is room for it beside the
 * limit's sign ([roomBeside]); where its words are too long for that, and where nothing stands higher, it stands above.
 * With the [gearAbove] the engine's figure they reach a little higher.
 */
@Composable
private fun RestOverReadings(roomBeside: Boolean, gearAbove: Boolean, rest: @Composable () -> Unit, readings: @Composable () -> Unit) {
    Layout(contents = listOf({ Box { rest() } }, { Box { readings() } })) { (restPart, readingsPart), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val below = readingsPart.single().measure(loose)
        val pill = restPart.single().measure(loose)
        val sign = (60.dp * fontScale.coerceAtMost(1.3f)).roundToPx()
        val beside = roomBeside && pill.width <= constraints.maxWidth - sign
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
