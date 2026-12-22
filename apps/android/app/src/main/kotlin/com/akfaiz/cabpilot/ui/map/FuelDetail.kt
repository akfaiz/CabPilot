package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.FuelExtras
import com.akfaiz.cabpilot.core.presentation.GameFigures
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.EnergyGlyph
import com.akfaiz.cabpilot.ui.components.FuelGlyph
import com.akfaiz.cabpilot.ui.components.ProgressBar
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlin.math.abs

/**
 * What the fuel reading is about: how much is in the tank and how much it holds, over a bar marked where the game starts
 * to warn; how far that goes and what the truck burns, by the game's figures; whether that reaches the job's
 * destination; the AdBlue of a truck that has it; and a way to fuel ([onFindFuel], null while there is none to ask
 * for). An electric truck has a battery and kWh in place of the tank and liters. A figure the PC does not send is left out, with what is worked out from it.
 */
@Composable
fun FuelDetail(
    readings: Readings,
    extras: FuelExtras,
    fresh: Boolean,
    game: GameFigures?,
    rangeKm: Float?,
    onFindFuel: (() -> Unit)?,
    onDismiss: () -> Unit,
    right: () -> Int,
    bottom: () -> Int,
    modifier: Modifier = Modifier,
) {
    val electric = readings.electric
    DetailCard(
        title = stringResource(if (electric) R.string.battery_detail_title else R.string.fuel_detail_title),
        glyph = { color, size -> EnergyGlyph(electric, color, size) },
        onDismiss = onDismiss,
        right = right,
        bottom = bottom,
        modifier = modifier,
        action = onFindFuel?.let { find -> { ActionButton(stringResource(R.string.nav_find_fuel), find, Modifier.fillMaxWidth()) { FuelGlyph(it, 20.dp) } } },
    ) {
        val liters = readings.fuelLiters
        val capacity = readings.fuelCapacityLiters
        val percent = readings.fuelPercent
        // Old figures are dimmed, as on the readings.
        Column(Modifier.alpha(if (fresh) 1f else 0.45f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (readings.lowFuel) Text(stringResource(if (electric) R.string.unit_battery_low else R.string.unit_fuel_low), style = CabType.label, color = StatusColors.problem)
            val tank = when {
                liters == null -> "–"
                capacity == null -> stringResource(if (electric) R.string.battery_kwh else R.string.fuel_liters, liters)
                else -> stringResource(if (electric) R.string.battery_detail_of else R.string.fuel_detail_of, liters, capacity)
            }
            Figure(stringResource(if (electric) R.string.battery_detail_charge else R.string.fuel_detail_tank), tank, alert = readings.lowFuel)
            if (percent != null) {
                ProgressBar({ percent / 100f }, color = if (readings.lowFuel) StatusColors.problem else Cab.colors.accent, mark = extras.warningShare)
                Figure(stringResource(R.string.fuel_detail_level), stringResource(R.string.fuel_percent, percent), alert = readings.lowFuel)
            }
            readings.fuelRangeKm?.let { Figure(stringResource(R.string.fuel_detail_range), stringResource(R.string.nav_distance_km, "%,d".format(it))) }
            extras.litersPer100Km?.let { Figure(stringResource(R.string.fuel_detail_consumption), useWords(it, electric)) }
            Display.fuelSpareKm(game, rangeKm)?.let { spare ->
                val words = if (spare < 0) R.string.fuel_detail_short else R.string.fuel_detail_spare
                Text(
                    stringResource(words, stringResource(R.string.nav_distance_km, "%,d".format(abs(spare)))),
                    style = CabType.note,
                    color = if (spare < 0) StatusColors.problem else Cab.colors.inkQuiet,
                )
            }
            extras.adblue?.let { AdBlueFigures(it) }
        }
    }
}

@Composable
private fun AdBlueFigures(adblue: FuelExtras.AdBlue) {
    val ink = if (adblue.low) StatusColors.problem else Cab.colors.ink
    RowLine()
    Text(stringResource(if (adblue.low) R.string.adblue_detail_low else R.string.adblue_detail_title), style = CabType.label, color = ink)
    val tank = adblue.capacityLiters?.let { stringResource(R.string.fuel_detail_of, adblue.liters, it) } ?: stringResource(R.string.fuel_liters, adblue.liters)
    Figure(stringResource(R.string.fuel_detail_tank), tank, alert = adblue.low)
    adblue.percent?.let { percent -> ProgressBar({ percent / 100f }, color = if (adblue.low) StatusColors.problem else Cab.colors.accent) }
    adblue.litersPer100Km?.let { Figure(stringResource(R.string.fuel_detail_consumption), useWords(it)) }
}

/** Per 100 km, as fuel is told; a battery's per kilometer, as the longer unit leaves its row no room. */
@Composable
private fun useWords(per100Km: Float, electric: Boolean = false): String =
    if (electric) stringResource(R.string.battery_detail_per_km, "%.2f".format(per100Km / 100f))
    else stringResource(R.string.fuel_detail_per_100km, "%.1f".format(per100Km))
