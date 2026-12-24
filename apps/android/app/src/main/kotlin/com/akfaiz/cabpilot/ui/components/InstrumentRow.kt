package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.InstrumentKind
import com.akfaiz.cabpilot.core.presentation.Lamp

/** The room between two small gauges, and how many share the width of a large one. */
val InstrumentGap = 8.dp
const val INSTRUMENTS_IN_ROW = 3

/** What a small gauge says: its figure, the unit or whatever else stands under it, and all of it for a screen reader. */
internal class InstrumentWords(val figure: String, val unit: String?, val description: String)

/**
 * The small gauges that stand under the speed or, not [bySpeed], under the engine. Each is as large as if the row were
 * full. The tanks' open the details of the fuel ([onFuel]).
 */
@Composable
fun InstrumentRow(readings: Readings, bySpeed: Boolean, retro: Boolean, fresh: Boolean, onFuel: () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val size = minOf(maxHeight, (maxWidth - InstrumentGap * (INSTRUMENTS_IN_ROW - 1)) / INSTRUMENTS_IN_ROW)
        Row(Modifier.fillMaxSize(), Arrangement.spacedBy(InstrumentGap, Alignment.CenterHorizontally), Alignment.CenterVertically) {
            for (instrument in readings.shownInstruments.filter { it.kind.bySpeed == bySpeed }) {
                val tank = instrument.kind == InstrumentKind.FUEL || instrument.kind == InstrumentKind.ADBLUE
                // The AdBlue is told of in the fuel's details, which are hidden with it.
                val onClick = onFuel.takeIf { tank && readings.shows(TelemetryWidget.FUEL) }
                val words = instrumentWords(instrument, readings)
                if (retro) RetroInstrument(instrument, words, size, readings.electric, fresh, onClick) else DigitalInstrument(instrument, words, size, readings.electric, fresh, onClick)
            }
        }
    }
}

@Composable
private fun instrumentWords(instrument: Instrument, readings: Readings): InstrumentWords {
    val units = LocalUnits.current
    val whole = "%.0f".format(instrument.value)
    val tenths = "%.1f".format(instrument.value)
    val name = stringResource(
        when (instrument.kind) {
            InstrumentKind.FUEL -> R.string.widget_fuel
            InstrumentKind.ADBLUE -> R.string.widget_adblue
            InstrumentKind.AIR_PRESSURE -> R.string.widget_air_pressure
            InstrumentKind.COOLANT -> R.string.widget_coolant
            InstrumentKind.OIL_PRESSURE -> R.string.widget_oil_pressure
            InstrumentKind.BATTERY -> R.string.widget_battery
        },
    )
    return when (instrument.kind) {
        InstrumentKind.FUEL -> InstrumentWords(fuelWords(readings), readings.fuelRange?.let { stringResource(units.longDistance, "%,d".format(it)) }, fuelDescription(readings))
        InstrumentKind.ADBLUE -> {
            val figure = stringResource(if (instrument.share == null) units.volume else R.string.fuel_percent, instrument.value.toInt())
            InstrumentWords(figure, name, "$name $figure")
        }
        else -> {
            val pressure = instrument.kind == InstrumentKind.AIR_PRESSURE || instrument.kind == InstrumentKind.OIL_PRESSURE
            val figure = if (instrument.kind == InstrumentKind.COOLANT || (pressure && units == UnitSystem.IMPERIAL)) whole else tenths
            val unit = stringResource(if (pressure) units.pressure else if (instrument.kind == InstrumentKind.COOLANT) units.degrees else R.string.unit_volt)
            InstrumentWords(figure, unit, "$name $figure $unit")
        }
    }
}

@Composable
internal fun InstrumentGlyph(kind: InstrumentKind, electric: Boolean, color: Color, size: Dp) = when (kind) {
    InstrumentKind.FUEL -> EnergyGlyph(electric, color, size)
    InstrumentKind.ADBLUE -> LampGlyph(Lamp.ADBLUE, color, size)
    InstrumentKind.AIR_PRESSURE -> LampGlyph(Lamp.AIR_PRESSURE, color, size)
    InstrumentKind.COOLANT -> LampGlyph(Lamp.WATER_TEMPERATURE, color, size)
    InstrumentKind.OIL_PRESSURE -> LampGlyph(Lamp.OIL_PRESSURE, color, size)
    InstrumentKind.BATTERY -> LampGlyph(Lamp.BATTERY, color, size)
}
