package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** What a row of chips takes at the usual text size; with less room, as on a phone held upright, they stand tighter. */
private val ChipsWidth = 400.dp

private fun chipFigure(tight: Boolean) = TabularNumbers.copy(fontSize = if (tight) 15.sp else 16.sp, lineHeight = 20.sp, fontWeight = FontWeight.Bold)
private fun speedNumber(tight: Boolean) = TabularNumbers.copy(fontSize = if (tight) 24.sp else 26.sp, lineHeight = 30.sp, fontWeight = FontWeight.Bold)

/**
 * The readings of the minimalist layout, each a figure on a small chip: the speed beside the road's limit, the gear,
 * the engine and the fuel, without those the driver hid. They keep the text size setting, and take a second row where one is too short for them.
 */
@Composable
internal fun MinimalistReadings(readings: Readings, fresh: Boolean, onFuel: () -> Unit, modifier: Modifier, dials: Modifier) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomStart) {
        Chips(readings, fresh, tight = maxWidth < ChipsWidth * LocalDensity.current.fontScale, dials, onFuel)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Chips(readings: Readings, fresh: Boolean, tight: Boolean, modifier: Modifier, onFuel: () -> Unit) {
    val figure = chipFigure(tight)
    val visibility = freshVisibility(fresh)
    FlowRow(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(if (tight) 6.dp else 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        SpeedChip(readings, tight, visibility)
        readings.cruise?.takeIf { readings.showsCruise }?.let {
            Chip(stringResource(LocalUnits.current.cruiseDescription, it.toString()), tight, visibility) {
                CruiseGlyph(Cab.colors.accent, 18.dp)
                Text(it.toString(), style = figure, maxLines = 1, softWrap = false)
            }
        }
        val engine = readings.shows(TelemetryWidget.ENGINE)
        if (readings.shows(TelemetryWidget.GEAR)) {
            // The gear is read out with the engine, as in the other layouts.
            Chip(if (engine) "" else stringResource(R.string.map_gear_description, readings.gear), tight, visibility) { Text(readings.gear, style = figure, maxLines = 1, softWrap = false) }
        }
        if (engine) {
            val tooFast = (readings.rpm ?: 0) >= RpmTooFast.start
            Chip(engineDescription(readings), tight, visibility) {
                Text(rpmWords(readings), style = figure, color = if (tooFast) StatusColors.problem else Cab.colors.ink, maxLines = 1, softWrap = false)
                Text(stringResource(R.string.unit_rpm), style = CabType.caption, maxLines = 1, softWrap = false)
            }
        }
        if (readings.shows(TelemetryWidget.FUEL)) {
            val fuelInk = if (readings.fuelAlert) StatusColors.problem else Cab.colors.ink
            Chip(fuelDescription(readings), tight, visibility, onFuel) {
                EnergyGlyph(readings.electric, fuelInk, 18.dp)
                Text(fuelWords(readings), style = figure, color = fuelInk, maxLines = 1, softWrap = false)
            }
        }
    }
}

@Composable
private fun SpeedChip(readings: Readings, tight: Boolean, visibility: State<Float>) {
    val speed = readings.shows(TelemetryWidget.SPEED)
    val limit = readings.limit.takeIf { readings.shows(TelemetryWidget.SPEED_LIMIT) }
    if (!speed && limit == null) return
    val description = speedDescription(readings)
    val side = if (tight) 8.dp else 12.dp
    val sign = 30.dp * LocalDensity.current.fontScale
    Panel(shape = CabShapes.button, elevation = OverlayElevation) {
        Row(
            Modifier.heightIn(min = 40.dp).padding(start = if (limit != null) minOf(side, 6.dp) else side, end = if (speed) side else minOf(side, 6.dp), top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(if (tight) 6.dp else 8.dp),
        ) {
            limit?.let { LimitSign(it, sign, Modifier, visibility, elevation = 0.dp) }
            if (speed) Row(
                Modifier.clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value },
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                val ink = if (readings.overLimit) StatusColors.problem else Cab.colors.ink
                Text(speedWords(readings), Modifier.alignByBaseline(), style = speedNumber(tight), color = ink, maxLines = 1, softWrap = false)
                Text(stringResource(LocalUnits.current.speedWord), Modifier.alignByBaseline(), style = CabType.caption, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A small face that floats over the map; what is on it is dimmed by [visibility], the face never. An empty [description] says nothing. */
@Composable
private fun Chip(description: String, tight: Boolean, visibility: State<Float>, onClick: (() -> Unit)? = null, content: @Composable RowScope.() -> Unit) {
    val spoken = if (description.isEmpty()) Modifier.clearAndSetSemantics {} else Modifier.describedButton(description, onClick)
    Panel(spoken, shape = CabShapes.inner, elevation = OverlayElevation) {
        Row(
            Modifier.pressable(onClick).heightIn(min = 32.dp).padding(horizontal = if (tight) 8.dp else 11.dp, vertical = 4.dp).graphicsLayer { alpha = visibility.value },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp),
            content = content,
        )
    }
}
