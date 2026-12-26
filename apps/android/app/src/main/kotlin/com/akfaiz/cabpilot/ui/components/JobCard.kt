package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.JobFigures
import com.akfaiz.cabpilot.core.presentation.TripWarning
import com.akfaiz.cabpilot.core.presentation.money
import com.akfaiz.cabpilot.core.presentation.pounds
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.DashboardRed
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** The colors of the job's words on what they stand on. [note] is for what is still to be done. */
private class JobInks(val ink: Color, val quiet: Color, val alert: Color, val note: Color)

/**
 * The job in two lines: what is carried and the pay, then how long is left to deliver it and the weight. The time is red
 * where it is up or does not last to the destination. A coach has its next stop and its passengers in place of the load
 * and the weight, and the time to its departure while it waits at the first stop. What is still to be picked up is said
 * under them. What the game does not tell is left out. Nothing with no job, or while it is hidden.
 */
@Composable
fun JobCard(readings: Readings, fresh: Boolean, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val job = readings.job?.takeIf { readings.showsJob } ?: return
    val description = jobDescription(readings, job)
    val visibility = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "jobFresh")
    val lines: @Composable (JobInks, Boolean, Modifier) -> Unit = { inks, small, inside ->
        JobLines(readings, job, inks, small, inside.fillMaxWidth().graphicsLayer { alpha = visibility.value })
    }
    // On the dashboard it stands straight on the panel, or on the display, as the other figures of the trip.
    val onPanel = modifier.clip(CabShapes.inner).pressable(onOpen).describedButton(description, onOpen)
    val inPanel = Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
    when (LocalPanelStyle.current) {
        DashboardStyle.MODERN -> Column(onPanel) { lines(JobInks(Cab.colors.ink, Cab.colors.inkQuiet, DashboardRed, Cab.colors.accent), true, inPanel) }
        DashboardStyle.RETRO -> Column(onPanel) { lines(JobInks(GlassLit, GlassQuiet, AlertInk, GlassLit), true, inPanel) }
        null -> {
            val small = LocalSmallOverlay.current
            Panel(modifier.describedButton(description, onOpen), shape = if (small) CabShapes.button else CabShapes.card, elevation = OverlayElevation) {
                Column(Modifier.pressable(onOpen)) {
                    lines(
                        JobInks(Cab.colors.ink, Cab.colors.inkQuiet, StatusColors.problem, Cab.colors.accent), small,
                        if (small) Modifier.padding(horizontal = 12.dp, vertical = 7.dp) else Modifier.padding(start = 16.dp, end = 16.dp, top = 9.dp, bottom = 10.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun JobLines(readings: Readings, job: JobFigures, inks: JobInks, small: Boolean, modifier: Modifier) {
    val caption = CabType.caption
    Column(modifier, verticalArrangement = Arrangement.spacedBy(if (small) 1.dp else 3.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            JobGlyph(job, if (small) inks.quiet else inks.ink, if (small) 18.dp else 20.dp)
            // The name gives way, never the pay.
            Text(jobName(job), Modifier.weight(1f), style = if (small) CabType.label else CabType.heading, color = inks.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            job.income?.let {
                Text(money(it, readings.game), style = TabularNumbers.copy(fontSize = if (small) 14.sp else 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold), color = inks.ink, maxLines = 1, softWrap = false)
            }
        }
        val time = jobTime(job)
        val load = job.coach?.onBoard?.let { pluralStringResource(R.plurals.coach_passengers, it, it) } ?: job.massKg?.let { massWords(it) }
        if (time != null || load != null) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (time != null) {
                val alert = readings.jobAlert
                Text(time.label, Modifier.alignByBaseline(), style = caption, color = if (alert) inks.alert else inks.quiet, maxLines = 1, softWrap = false)
                time.left?.let {
                    Text(it, Modifier.alignByBaseline(), style = TabularNumbers.copy(fontSize = if (small) 16.sp else 18.sp, lineHeight = if (small) 20.sp else 23.sp, fontWeight = FontWeight.Bold), color = if (alert) inks.alert else inks.ink, maxLines = 1, softWrap = false)
                }
            }
            if (load != null) {
                Text(load, Modifier.weight(1f).alignByBaseline(), style = caption, color = inks.quiet, textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (job.toPickUp) Text(pickUpWords(job), style = caption, color = inks.note, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The job as one figure: its picture and the time left to deliver it, or the picture alone where there is no room for that ([brief]). */
@Composable
internal fun JobPill(readings: Readings, fresh: Boolean, onOpen: () -> Unit, brief: Boolean, narrow: Boolean) {
    val job = readings.job?.takeIf { readings.showsJob } ?: return
    val figure = jobTime(job)?.let { it.left ?: it.label }.takeUnless { brief }
    FigurePill(figure, null, jobDescription(readings, job), alert = readings.jobAlert, fresh = fresh, onClick = onOpen, narrow = narrow) { ink, size -> JobGlyph(job, ink, size) }
}

@Composable
private fun JobGlyph(job: JobFigures, color: Color, size: Dp) = if (job.coach != null) CoachGlyph(color, size) else CargoGlyph(color, size)

/** What the job is called: its load, or the stop a coach drives to. */
@Composable
private fun jobName(job: JobFigures): String = job.cargo ?: job.coach?.nextStop ?: job.to ?: stringResource(R.string.job_title)

/** What a time is about, and the time; null [left] where the label says it all. */
private class JobTime(val label: String, val left: String?)

@Composable
private fun jobTime(job: JobFigures): JobTime? {
    val departs = job.coach?.departsInMinutes
    return when {
        job.late -> JobTime(stringResource(R.string.job_late), null)
        departs != null -> JobTime(stringResource(R.string.coach_departs), minutesWords(departs))
        else -> job.dueInMinutes?.let { JobTime(stringResource(R.string.job_due), minutesWords(it)) }
    }
}

@Composable
private fun jobDescription(readings: Readings, job: JobFigures): String {
    val time = jobTime(job)
    return listOfNotNull(
        stringResource(R.string.job_title),
        jobName(job),
        time?.let { listOfNotNull(it.label, it.left).joinToString(" ") },
        tripWarningWords(TripWarning.DEADLINE, readings.electric).takeIf { TripWarning.DEADLINE in readings.warnings && !job.late },
        job.income?.let { money(it, readings.game) },
        pickUpWords(job).takeIf { job.toPickUp },
    ).joinToString()
}

@Composable
internal fun pickUpWords(job: JobFigures): String = stringResource(if (job.coach != null) R.string.coach_to_pick_up else R.string.job_to_pick_up)

@Composable
internal fun minutesWords(minutes: Long): String = restWords(minutes.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())

/** A load's weight in the driver's units; whole tonnes without a fraction. */
@Composable
internal fun massWords(kg: Int): String =
    if (LocalUnits.current == UnitSystem.IMPERIAL) stringResource(R.string.job_pounds, "%,d".format(Display.pounds(kg)))
    else stringResource(R.string.job_tonnes, if (kg % 1000 == 0) "%,d".format(kg / 1000) else "%,.1f".format(kg / 1000f))
