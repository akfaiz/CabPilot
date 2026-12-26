package com.akfaiz.cabpilot.ui.map

import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.roadLength
import com.akfaiz.cabpilot.ui.components.longDistance
import com.akfaiz.cabpilot.ui.components.LocalUnits
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.presentation.CoachFigures
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.presentation.money
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.CargoGlyph
import com.akfaiz.cabpilot.ui.components.CheckGlyph
import com.akfaiz.cabpilot.ui.components.CoachGlyph
import com.akfaiz.cabpilot.ui.components.LampGlyph
import com.akfaiz.cabpilot.ui.components.PlaceGlyph
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RepairGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.WarningGlyph
import com.akfaiz.cabpilot.ui.components.damageName
import com.akfaiz.cabpilot.ui.components.lampName
import com.akfaiz.cabpilot.ui.components.massWords
import com.akfaiz.cabpilot.ui.components.minutesWords
import com.akfaiz.cabpilot.ui.components.pickUpWords
import com.akfaiz.cabpilot.ui.components.tripWarningWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors

/** Old figures are dimmed, as on the readings. */
private fun Modifier.dimmedWhenOld(fresh: Boolean): Modifier = alpha(if (fresh) 1f else 0.45f)

/** What each lit lamp says. */
@Composable
fun LampDetail(lamps: List<Lamp>, fresh: Boolean, onDismiss: () -> Unit, right: () -> Int, bottom: () -> Int, modifier: Modifier = Modifier) {
    DetailCard(stringResource(R.string.lamps_title), { color, size -> WarningGlyph(color, size) }, onDismiss, right, bottom, modifier) {
        Column(Modifier.dimmedWhenOld(fresh), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (lamp in lamps) {
                Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    LampGlyph(lamp, StatusColors.problem, 22.dp)
                    Text(stringResource(lampName(lamp)), style = CabType.label)
                }
            }
        }
    }
}

/** The damage of each part, and a way to a repair service ([onFindRepair], null while there is none to ask for). */
@Composable
fun DamageDetail(damage: DamageFigures, fresh: Boolean, onFindRepair: (() -> Unit)?, onDismiss: () -> Unit, right: () -> Int, bottom: () -> Int, modifier: Modifier = Modifier) {
    DetailCard(
        title = stringResource(R.string.damage_title),
        glyph = { color, size -> RepairGlyph(color, size) },
        onDismiss = onDismiss,
        right = right,
        bottom = bottom,
        modifier = modifier,
        action = onFindRepair?.let { find -> { ActionButton(stringResource(R.string.nav_find_repair), find, Modifier.fillMaxWidth()) { RepairGlyph(it, 20.dp) } } },
    ) {
        Column(Modifier.dimmedWhenOld(fresh), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for ((part, percent) in damage.parts) {
                Figure(stringResource(damageName(part)), stringResource(R.string.fuel_percent, percent), alert = percent >= DamageFigures.HIGH_PERCENT)
            }
        }
    }
}

/** What is carried, from where to where, by when and for how much; for a coach, its stops and passengers. A figure the PC does not send is left out. */
@Composable
fun JobDetail(job: JobFigures, readings: Readings, fresh: Boolean, onDismiss: () -> Unit, right: () -> Int, bottom: () -> Int, over: () -> IntRect?, modifier: Modifier = Modifier) {
    DetailCard(stringResource(R.string.job_title), { color, size -> if (job.coach != null) CoachGlyph(color, size) else CargoGlyph(color, size) }, onDismiss, right, bottom, modifier, over = over) {
        Column(Modifier.dimmedWhenOld(fresh), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val coach = job.coach
            if (job.toPickUp) Text(pickUpWords(job), style = CabType.note, color = Cab.colors.inkQuiet)
            job.cargo?.let { Words(stringResource(R.string.job_cargo), it) }
            if (coach != null) {
                for (stop in coach.stops) CoachStopLine(stop)
                coach.onBoard?.let { Figure(stringResource(R.string.coach_on_board), "%,d".format(it)) }
                coach.satisfactionPercent?.let { Figure(stringResource(R.string.coach_satisfaction), stringResource(R.string.fuel_percent, it)) }
                coach.departsInMinutes?.let { Figure(stringResource(R.string.coach_departs), minutesWords(it), alert = it <= 0) }
            } else {
                job.from?.let { Words(stringResource(R.string.job_from), it) }
                job.to?.let { Words(stringResource(R.string.job_to), it) }
            }
            val units = LocalUnits.current
            job.massKg?.let { Figure(stringResource(R.string.job_mass), massWords(it)) }
            job.dueInMinutes?.let {
                val left = if (job.late) stringResource(R.string.job_late) else minutesWords(it)
                Figure(stringResource(R.string.job_due), left, alert = readings.jobAlert)
                if (!job.late && readings.jobAlert) Text(tripWarningWords(TripWarning.DEADLINE, readings.electric), style = CabType.note, color = StatusColors.problem)
            }
            job.distanceKm?.let { Figure(stringResource(R.string.job_distance), stringResource(units.longDistance, "%,d".format(Display.roadLength(it, units)))) }
            job.income?.let { Figure(stringResource(R.string.job_income), money(it, readings.game)) }
        }
    }
}

/** A stop of a coach job: ticked once it is made, in the accent while it is the next, and who gets on and off there. */
@Composable
private fun CoachStopLine(stop: CoachFigures.Stop) {
    val passengers = listOfNotNull(
        stop.leaving?.let { stringResource(R.string.coach_leaving, it) },
        stop.boarding?.let { stringResource(R.string.coach_boarding, it) },
    ).joinToString()
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        when (stop.place) {
            CoachFigures.Place.MADE -> CheckGlyph(Cab.colors.inkQuiet, 20.dp)
            CoachFigures.Place.NEXT -> PlaceGlyph(Cab.colors.accent, 20.dp)
            CoachFigures.Place.LATER -> PlaceGlyph(Cab.colors.inkQuiet, 20.dp)
        }
        Column(Modifier.weight(1f)) {
            val name = stop.name ?: stringResource(R.string.coach_stop)
            Text(name, style = CabType.label, color = if (stop.place == CoachFigures.Place.MADE) Cab.colors.inkQuiet else Cab.colors.ink)
            if (passengers.isNotEmpty()) Text(passengers, style = CabType.note, color = Cab.colors.inkQuiet)
        }
    }
}

/** What something is, and under it the words for it, on as many lines as they take. */
@Composable
private fun Words(label: String, words: String) {
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        Text(label, style = CabType.note, color = Cab.colors.inkQuiet)
        Text(words, style = CabType.label)
    }
}

/** What a banner says of something that happened. */
@Composable
internal fun eventWords(event: GameEvent, game: GameKind): String {
    val amount = event.amount?.let { money(it, game) } ?: "–"
    return when (event.kind) {
        GameEventKind.FINED -> stringResource(R.string.event_fined, amount, stringResource(offenceName(event.offence)))
        GameEventKind.TOLLGATE_PAID -> stringResource(R.string.event_toll, amount)
        GameEventKind.FERRY -> crossingWords(event, amount, R.string.event_ferry_line, R.string.event_ferry)
        GameEventKind.TRAIN -> crossingWords(event, amount, R.string.event_train_line, R.string.event_train)
        GameEventKind.JOB_DELIVERED -> event.earnedXp?.let { stringResource(R.string.event_delivered_xp, amount, it) } ?: stringResource(R.string.event_delivered, amount)
        GameEventKind.UNKNOWN -> ""
    }
}

/** A ferry or train with the places it joins ([line]), or without them ([plain]) when the game does not name both. */
@Composable
private fun crossingWords(event: GameEvent, amount: String, line: Int, plain: Int): String {
    val (from, to) = event.from to event.to
    return if (from != null && to != null) stringResource(line, from, to, amount) else stringResource(plain, amount)
}

/** The words for a fine's offence as the game names it; one this app does not know is just a fine. */
private fun offenceName(offence: String?): Int = when (offence) {
    "crash" -> R.string.offence_crash
    "avoid_sleeping" -> R.string.offence_avoid_sleeping
    "wrong_way" -> R.string.offence_wrong_way
    "speeding_camera" -> R.string.offence_speeding_camera
    "no_lights" -> R.string.offence_no_lights
    "red_signal" -> R.string.offence_red_signal
    "speeding" -> R.string.offence_speeding
    "avoid_weighing" -> R.string.offence_avoid_weighing
    "illegal_trailer" -> R.string.offence_illegal_trailer
    "avoid_inspection" -> R.string.offence_avoid_inspection
    "illegal_border_crossing" -> R.string.offence_illegal_border_crossing
    "hard_shoulder_violation" -> R.string.offence_hard_shoulder_violation
    "damaged_vehicle_usage" -> R.string.offence_damaged_vehicle_usage
    else -> R.string.offence_generic
}
