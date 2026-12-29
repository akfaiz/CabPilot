package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.DamagePart
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.ui.theme.StatusColors

/** Which of the truck's small cards was pressed. */
enum class TruckCard { WARNINGS, DAMAGE, JOB }

/**
 * The truck's lit lamps, its damage and the job: a small card each, only while there is something to say and the driver
 * did not hide it. The job is one figure here, the time left to deliver it, or its picture alone without [jobTime];
 * [JobCard] says more. Where there is all but no room ([tight]) each is one picture: a single warning sign for the lamps,
 * and the damage without its figure. Only those in [cards] are shown.
 */
@Composable
fun TruckPills(
    readings: Readings,
    fresh: Boolean,
    onOpen: (TruckCard) -> Unit,
    tight: Boolean = false,
    cards: List<TruckCard> = TruckCard.entries,
    jobTime: Boolean = false,
) {
    if (readings.showsLamps && TruckCard.WARNINGS in cards) {
        val names = readings.lamps.map { stringResource(lampName(it)) }.joinToString()
        FigurePill(null, null, stringResource(R.string.lamps_description, names), alert = false, fresh = fresh, onClick = { onOpen(TruckCard.WARNINGS) }, narrow = tight) { _, size ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (tight) WarningGlyph(StatusColors.problem, size) else for (lamp in readings.lamps) LampGlyph(lamp, StatusColors.problem, size)
            }
        }
    }
    readings.damage?.takeIf { readings.showsDamage && TruckCard.DAMAGE in cards }?.let { damage ->
        val figure = stringResource(R.string.fuel_percent, damage.worst)
        FigurePill(figure.takeUnless { tight }, null, stringResource(R.string.damage_description, figure), alert = damage.high, fresh = fresh, onClick = { onOpen(TruckCard.DAMAGE) }, narrow = tight, label = stringResource(R.string.damage_title), share = damage.worst / 100f) { ink, size -> RepairGlyph(ink, size) }
    }
    if (TruckCard.JOB in cards) JobPill(readings, fresh, { onOpen(TruckCard.JOB) }, brief = tight || !jobTime, narrow = tight)
}

fun lampName(lamp: Lamp): Int = when (lamp) {
    Lamp.PARKING_BRAKE -> R.string.lamp_parking_brake
    Lamp.AIR_PRESSURE -> R.string.lamp_air_pressure
    Lamp.BRAKES_LOCKED -> R.string.lamp_brakes_locked
    Lamp.OIL_PRESSURE -> R.string.lamp_oil_pressure
    Lamp.WATER_TEMPERATURE -> R.string.lamp_water_temperature
    Lamp.BATTERY -> R.string.lamp_battery
    Lamp.ADBLUE -> R.string.adblue_detail_low
}

fun damageName(part: DamagePart): Int = when (part) {
    DamagePart.ENGINE -> R.string.damage_engine
    DamagePart.TRANSMISSION -> R.string.damage_transmission
    DamagePart.CABIN -> R.string.damage_cabin
    DamagePart.CHASSIS -> R.string.damage_chassis
    DamagePart.WHEELS -> R.string.damage_wheels
    DamagePart.TRAILER -> R.string.damage_trailer
    DamagePart.CARGO -> R.string.damage_cargo
}
