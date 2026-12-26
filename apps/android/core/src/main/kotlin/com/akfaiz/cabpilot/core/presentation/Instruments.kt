package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.Vehicle

/** The small gauges of the dashboard, in the order they stand: what the truck uses up, then how the engine is. */
enum class InstrumentKind(val widget: TelemetryWidget) {
    FUEL(TelemetryWidget.FUEL),
    ADBLUE(TelemetryWidget.ADBLUE),
    AIR_PRESSURE(TelemetryWidget.AIR_PRESSURE),
    COOLANT(TelemetryWidget.COOLANT),
    OIL_PRESSURE(TelemetryWidget.OIL_PRESSURE),
    BATTERY(TelemetryWidget.BATTERY),
    ;

    /** It stands under the speed; the others are the engine's and stand under its gauge. */
    val bySpeed: Boolean get() = this <= AIR_PRESSURE
}

/** What one small gauge shows. The shares are of its scale, from 0 to 1. */
data class Instrument(
    val kind: InstrumentKind,
    /** In the units shown: percent for a tank whose size is known, liters or gallons (a battery's kWh) for another. */
    val value: Float,
    /** Null for a tank whose size is not known: then there is only the figure. */
    val share: Float?,
    /** The game warns below this; null when it does not say. */
    val low: Float? = null,
    /** The game warns above this; null when it does not say. */
    val high: Float? = null,
    /** It is red: the game's warning is lit, or the fuel does not last to the destination. */
    val alert: Boolean = false,
) {
    companion object {
        // Where each scale ends. The needle rests there for what is past it.
        private const val AIR_KPA = 1_000f
        private const val OIL_KPA = 700f
        private const val COOLEST_C = 40f
        private const val HOTTEST_C = 120f

        /** A truck has a system of 24 volts or, in America, of 12: each scale goes from two thirds of that to four. */
        private const val LARGE_BATTERY_VOLTS = 24f
        private const val SMALL_BATTERY_VOLTS = 12f

        /** Every gauge there is something to show on; one the game does not tell of is left out. */
        fun of(vehicle: Vehicle?, units: UnitSystem): List<Instrument> =
            if (vehicle == null) emptyList() else listOfNotNull(fuel(vehicle, units), adblue(vehicle, units), air(vehicle, units), coolant(vehicle, units), oil(vehicle, units), battery(vehicle))

        private fun fuel(vehicle: Vehicle, units: UnitSystem): Instrument? {
            val liters = vehicle.fuelLiters.told()?.coerceAtLeast(0f) ?: return null
            val percent = Display.fuelPercent(liters, vehicle.fuelCapacityLiters)
            val amount = if (vehicle.electric == true) liters else Display.volume(Math.round(liters), units).toFloat()
            return Instrument(
                InstrumentKind.FUEL, percent?.toFloat() ?: amount, percent?.let { it / 100f },
                low = vehicle.fuelWarningFactor?.takeIf { it > 0f && it < 1f }, alert = vehicle.fuelWarning == true,
            )
        }

        private fun adblue(vehicle: Vehicle, units: UnitSystem): Instrument? {
            val tank = FuelExtras.of(vehicle).adblue ?: return null
            return Instrument(InstrumentKind.ADBLUE, (tank.percent ?: Display.volume(tank.liters, units)).toFloat(), tank.percent?.let { it / 100f }, alert = tank.low)
        }

        private fun air(vehicle: Vehicle, units: UnitSystem): Instrument? {
            val kpa = vehicle.airPressureKpa.told() ?: return null
            return Instrument(
                InstrumentKind.AIR_PRESSURE, Display.pressure(kpa, units), share(kpa, 0f, AIR_KPA),
                low = vehicle.airPressureWarningKpa.told()?.let { share(it, 0f, AIR_KPA) },
                alert = vehicle.airPressureWarning == true || vehicle.airPressureEmergency == true,
            )
        }

        private fun coolant(vehicle: Vehicle, units: UnitSystem): Instrument? {
            val celsius = vehicle.waterTemperatureC.told() ?: return null
            return Instrument(
                InstrumentKind.COOLANT, Display.temperature(celsius, units).toFloat(), share(celsius, COOLEST_C, HOTTEST_C),
                high = vehicle.waterTemperatureWarningC.told()?.let { share(it, COOLEST_C, HOTTEST_C) }, alert = vehicle.waterTemperatureWarning == true,
            )
        }

        private fun oil(vehicle: Vehicle, units: UnitSystem): Instrument? {
            val kpa = vehicle.oilPressureKpa.told() ?: return null
            return Instrument(
                InstrumentKind.OIL_PRESSURE, Display.pressure(kpa, units), share(kpa, 0f, OIL_KPA),
                low = vehicle.oilPressureWarningKpa.told()?.let { share(it, 0f, OIL_KPA) }, alert = vehicle.oilPressureWarning == true,
            )
        }

        private fun battery(vehicle: Vehicle): Instrument? {
            val volts = vehicle.batteryVolts.told() ?: return null
            val warning = vehicle.batteryWarningVolts.told()
            // The level it warns at tells which system it is; a battery that is all but empty does not.
            val small = (warning ?: volts.takeIf { it > 1f } ?: LARGE_BATTERY_VOLTS) < (SMALL_BATTERY_VOLTS + LARGE_BATTERY_VOLTS) / 2
            val system = if (small) SMALL_BATTERY_VOLTS else LARGE_BATTERY_VOLTS
            val (from, to) = system * 2 / 3 to system * 4 / 3
            return Instrument(InstrumentKind.BATTERY, volts, share(volts, from, to), low = warning?.let { share(it, from, to) }, alert = vehicle.batteryVoltageWarning == true)
        }

        private fun Float?.told(): Float? = this?.takeIf { it.isFinite() }

        private fun share(value: Float, from: Float, to: Float): Float = ((value - from) / (to - from)).coerceIn(0f, 1f)
    }
}
