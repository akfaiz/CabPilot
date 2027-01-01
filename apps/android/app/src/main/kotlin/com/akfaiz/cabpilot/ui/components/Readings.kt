package com.akfaiz.cabpilot.ui.components

import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.TripWarning
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.Instrument
import com.akfaiz.cabpilot.core.presentation.InstrumentKind
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.Signals
import com.akfaiz.cabpilot.core.presentation.exactSpeed
import com.akfaiz.cabpilot.core.presentation.roadLength
import com.akfaiz.cabpilot.core.presentation.speed
import com.akfaiz.cabpilot.core.presentation.volume
import kotlin.math.roundToInt

/** What the dials and the pills show, already in the driver's units ([LocalUnits]); null is what the game does not say. */
data class Readings(
    val speed: Int?,
    val limit: Int?,
    val rpm: Int?,
    val gear: String,
    /** The share of the tank that is full. */
    val fuelPercent: Int?,
    /** What is in the tank, for a PC that does not send how much it holds. */
    val fuel: Int?,
    /** What the tank holds; null from a PC that does not send it. */
    val fuelCapacity: Int?,
    /** How far the fuel goes, as the game estimates it. */
    val fuelRange: Int?,
    /** The game's low fuel warning is lit. */
    val lowFuel: Boolean,
    /** The truck is electric: the fuel is its battery, and its liters are kWh. */
    val electric: Boolean,
    /** In-game minutes until the driver has to sleep. */
    val sleepMinutes: Int?,
    /** In-game minutes until the next mandatory break. */
    val breakMinutes: Int?,
    /** The speed the cruise control holds; null while it is off. */
    val cruise: Int? = null,
    /** The truck's odometer, as the game counts it. */
    val odometer: Int? = null,
    /** The dashboard's lamps that are lit. */
    val lamps: List<Lamp> = emptyList(),
    /** Null while nothing is damaged. */
    val damage: DamageFigures? = null,
    val job: JobFigures? = null,
    /** The lights and brakes the driver works. */
    val signals: Signals = Signals(),
    /** What the dashboard's small gauges show. */
    val instruments: List<Instrument> = emptyList(),
    /** The warning lamps that have a place on the dashboard, lit or not. */
    val lampPlaces: List<Lamp> = emptyList(),
    /** What the driver does not want on the map. */
    val shown: Set<TelemetryWidget> = TelemetryWidget.entries.toSet(),
    /** Why the truck will not get to the job's destination as it is going. */
    val warnings: Set<TripWarning> = emptySet(),
    val game: GameKind = GameKind.UNKNOWN,
    /** [speed] and [rpm] before they are rounded, for a scale that runs with them and would move in steps. */
    val exactSpeed: Float? = null,
    val exactRpm: Float? = null,
) {
    fun shows(widget: TelemetryWidget): Boolean = widget in shown

    /** The same with [warnings]: what does not last to the destination is red, as what the game warns of is. */
    fun warnedOf(warnings: Set<TripWarning>): Readings = copy(
        warnings = warnings,
        instruments = instruments.map { if (it.kind == InstrumentKind.FUEL && TripWarning.FUEL in warnings) it.copy(alert = true) else it },
    )

    /** The fuel is red: the game warns, or it does not last to the destination. */
    val fuelAlert: Boolean get() = lowFuel || TripWarning.FUEL in warnings

    /** The time to the sleep is red: within the last hour, or it does not last to the destination. */
    val sleepAlert: Boolean get() = sleepMinutes?.let(Display::restIsDue) == true || TripWarning.SLEEP in warnings

    /** The same of the break, which a long way has several of: only within the last hour, or where it says the sleep too. */
    val breakAlert: Boolean get() = breakMinutes?.let(Display::restIsDue) == true || (restsMerged && sleepAlert)

    /** The time to deliver the job is red: it is up, or it does not last to the destination. */
    val jobAlert: Boolean get() = job?.late == true || TripWarning.DEADLINE in warnings

    /** Whether what a stop of this [kind] is for stands on the map, to be red there and to open to the way to one. */
    fun tells(kind: StopKind): Boolean = when (kind) {
        StopKind.FUEL -> shows(TelemetryWidget.FUEL)
        StopKind.REST -> shows(TelemetryWidget.REST)
        else -> false
    }

    /** Whether each card beside the readings is there: the game tells it, and the driver did not hide it. */
    val showsLowFuel: Boolean get() = lowFuel && shows(TelemetryWidget.FUEL)
    val showsBreak: Boolean get() = breakMinutes != null && shows(TelemetryWidget.REST)
    val showsSleep: Boolean get() = sleepMinutes != null && shows(TelemetryWidget.REST)

    /** The set speed stands by the speed, and goes where that goes. */
    val showsCruise: Boolean get() = cruise != null && shows(TelemetryWidget.CRUISE) && shows(TelemetryWidget.SPEED)
    val showsLamps: Boolean get() = lamps.isNotEmpty() && shows(TelemetryWidget.WARNINGS)
    val showsDamage: Boolean get() = damage != null && shows(TelemetryWidget.DAMAGE)
    val shownInstruments: List<Instrument> get() = instruments.filter { shows(it.kind.widget) }
    val showsJob: Boolean get() = job != null && shows(TelemetryWidget.JOB)

    /** Both times are there and read the same, so the break, which comes first, says both. Anything at or under zero reads alike. */
    val restsMerged: Boolean get() = showsBreak && showsSleep && breakMinutes?.coerceAtLeast(0) == sleepMinutes?.coerceAtLeast(0)

    /** How many figures and pictures stand beside the job where the cards share a row: the lamps, the damage and the times left. */
    val figuresByJob: Int get() = listOf(showsLamps, showsDamage).count { it } + restFigures

    /** How many figures the card of the times left has. */
    val restFigures: Int get() = if (restsMerged) 1 else listOf(showsBreak, showsSleep).count { it }

    /** [exactSpeed] for what runs along a scale: it does not pass the limit before the figure does. */
    val scaleSpeed: Float? get() = exactSpeed?.let { if (limit != null && !overLimit) minOf(it, limit.toFloat()) else it }

    /** The truck is faster than the road allows. */
    val overLimit: Boolean get() = Display.isOverLimit(speed, limit)

    companion object {
        /** What a [snapshot] says of the truck, in [units]; of it the driver wants to see what is [shown]. */
        fun of(snapshot: TelemetrySnapshot?, units: UnitSystem, shown: Set<TelemetryWidget>): Readings {
            val vehicle = snapshot?.vehicle
            val electric = vehicle?.electric == true
            // A battery is in kWh in either system.
            val shownVolume = { liters: Float -> liters.roundToInt().let { if (electric) it else Display.volume(it, units) } }
            return Readings(
                speed = vehicle?.speedMps?.let { Display.speed(it, units) },
                limit = snapshot?.navigation?.speedLimitMps?.takeIf { it > 0f }?.let { Display.speed(it, units) },
                rpm = Display.engineRpm(vehicle?.engineRpm),
                gear = Display.gearLabel(vehicle?.gear).let { if ((vehicle?.gear ?: 0) > 0) "D$it" else it },
                fuelPercent = Display.fuelPercent(vehicle?.fuelLiters, vehicle?.fuelCapacityLiters),
                fuel = vehicle?.fuelLiters?.let(shownVolume),
                fuelCapacity = vehicle?.fuelCapacityLiters?.takeIf { it > 0f }?.let(shownVolume),
                fuelRange = vehicle?.fuelRangeKm?.takeIf { it > 0f }?.let { Display.roadLength(it.roundToInt(), units) },
                lowFuel = vehicle?.fuelWarning == true,
                electric = electric,
                sleepMinutes = vehicle?.restStopMinutes,
                breakMinutes = vehicle?.mandatoryBreakMinutes,
                cruise = vehicle?.cruiseControlMps?.let { Display.speed(it, units) }?.takeIf { it > 0 },
                odometer = vehicle?.odometerKm?.takeIf { it.isFinite() && it >= 0f }?.let { Display.roadLength(it.toInt(), units) },
                lamps = Lamp.lit(vehicle),
                damage = DamageFigures.of(snapshot?.damage),
                job = JobFigures.of(snapshot?.job, snapshot?.gameTimeMinutes, snapshot?.passengerSatisfaction),
                signals = Signals.of(vehicle),
                instruments = Instrument.of(vehicle, units),
                lampPlaces = Lamp.onDashboard(vehicle),
                shown = shown,
                game = snapshot?.game ?: GameKind.UNKNOWN,
                exactSpeed = vehicle?.speedMps?.let { Display.exactSpeed(it, units) },
                exactRpm = vehicle?.engineRpm?.takeIf { it.isFinite() && it >= 0f },
            )
        }
    }
}
