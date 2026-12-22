package com.akfaiz.cabpilot.ui.map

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
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameEventKind
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.presentation.DamageFigures
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.Lamp
import com.akfaiz.cabpilot.core.presentation.money
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.CargoGlyph
import com.akfaiz.cabpilot.ui.components.LampGlyph
import com.akfaiz.cabpilot.ui.components.RepairGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.WarningGlyph
import com.akfaiz.cabpilot.ui.components.damageName
import com.akfaiz.cabpilot.ui.components.lampName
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

/** What is carried, from where to where, by when and for how much. A figure the PC does not send is left out. */
@Composable
fun JobDetail(job: JobFigures, game: GameKind, fresh: Boolean, onDismiss: () -> Unit, right: () -> Int, bottom: () -> Int, modifier: Modifier = Modifier) {
    DetailCard(stringResource(R.string.job_title), { color, size -> CargoGlyph(color, size) }, onDismiss, right, bottom, modifier) {
        Column(Modifier.dimmedWhenOld(fresh), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (job.toPickUp) Text(stringResource(R.string.job_to_pick_up), style = CabType.note, color = Cab.colors.inkQuiet)
            job.cargo?.let { Words(stringResource(R.string.job_cargo), it) }
            job.from?.let { Words(stringResource(R.string.job_from), it) }
            job.to?.let { Words(stringResource(R.string.job_to), it) }
            job.massKg?.let { Figure(stringResource(R.string.job_mass), stringResource(R.string.job_tonnes, "%.1f".format(it / 1000f))) }
            job.dueInMinutes?.let {
                val left = if (job.late) stringResource(R.string.job_late) else restWordsOf(it)
                Figure(stringResource(R.string.job_due), left, alert = job.late)
            }
            job.distanceKm?.let { Figure(stringResource(R.string.job_distance), stringResource(R.string.nav_distance_km, "%,d".format(it))) }
            job.income?.let { Figure(stringResource(R.string.job_income), money(it, game)) }
        }
    }
}

@Composable
private fun restWordsOf(minutes: Long): String = com.akfaiz.cabpilot.ui.components.restWords(minutes.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())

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
        GameEventKind.JOB_DELIVERED -> event.earnedXp?.let { stringResource(R.string.event_delivered_xp, amount, it) } ?: stringResource(R.string.event_delivered, amount)
        GameEventKind.UNKNOWN -> ""
    }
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
