package com.akfaiz.cabpilot.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.InstrumentKind
import com.akfaiz.cabpilot.core.presentation.Lamp

internal val InFrameGap = 6.dp

/**
 * What the small gauges of a dashboard ask of its layout: how many dials share the width of a large one, and no more
 * than which [share] of the height of a wide screen they take. Those that are not dials say how high they are together.
 */
data class InstrumentRoom(val inRow: Int, val share: Float, private val height: Dp? = null) {
    /** How large each dial is with this [width] for the row, and how high the row then is. */
    fun dialIn(width: Dp): Dp = (width - RetroFrame * 2 - InFrameGap * (inRow - 1)) / inRow
    fun heightIn(width: Dp): Dp = height ?: (dialIn(width) + RetroFrame * 2)
}

/** Null while there are no small gauges, or where they stand elsewhere: then the large ones have their room. */
fun instrumentRoom(readings: Readings, style: DashboardStyle): InstrumentRoom? {
    val shown = readings.shownInstruments.ifEmpty { return null }
    // The side with the most counts for both, so the two large gauges are as large as each other.
    val most = shown.count { it.kind.bySpeed }.let { maxOf(it, shown.size - it) }
    return when (style) {
        DashboardStyle.MODERN -> InstrumentRoom(1, 0.26f, ModernBarHeight * most)
        // As in an American truck they are nearly instruments of their own: with less than three they are larger.
        DashboardStyle.RETRO -> InstrumentRoom(most.coerceIn(2, 3), 0.34f)
        // They are in the row along the bottom ([SignRow], [CockpitRow]), or stand under both together ([VfdInstruments]).
        DashboardStyle.SIGNS, DashboardStyle.VFD, DashboardStyle.COCKPIT -> null
    }
}

/** What a small gauge says: its figure, the unit or whatever else stands under it, and all of it for a screen reader. */
internal class InstrumentWords(val figure: String, val unit: String?, val description: String)

/** What stands under the figure of these is how far it goes, not a unit. */
internal val Tanks = setOf(TelemetryWidget.FUEL, TelemetryWidget.ADBLUE)

/** A small gauge with its words, and what a press on it does. */
internal class ShownInstrument(val instrument: Instrument, val words: InstrumentWords, val onClick: (() -> Unit)?)

/**
 * The small gauges that stand under the speed or, not [bySpeed], under the engine: dials, or bars in the modern [style].
 * The tanks' open the details of the fuel ([onFuel]).
 */
@Composable
fun InstrumentRow(readings: Readings, bySpeed: Boolean, style: DashboardStyle, fresh: Boolean, onFuel: () -> Unit) {
    val shown = shownInstruments(readings, onFuel).filter { it.instrument.kind.bySpeed == bySpeed }
    if (style == DashboardStyle.MODERN) return ModernInstruments(shown, readings.electric, fresh)
    instrumentRoom(readings, style)?.let { RetroInstruments(shown, it, readings.electric, fresh) }
}

/** All the small gauges the driver did not hide. The tanks' open the details of the fuel ([onFuel]). */
@Composable
internal fun shownInstruments(readings: Readings, onFuel: () -> Unit): List<ShownInstrument> = readings.shownInstruments.map { instrument ->
    // The AdBlue is told of in the fuel's details, which are hidden with it.
    ShownInstrument(instrument, instrumentWords(instrument, readings), onFuel.takeIf { instrument.kind.widget in Tanks && readings.shows(TelemetryWidget.FUEL) })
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
