package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.ui.theme.Cab

/*
 * The row along the bottom of the cockpit dashboard: the small gauges and the damage as upright scales with a pointer, and past thin lines the
 * times left and the job. Everything is sized with the row.
 */

/** The height the row is drawn for, and the width of a small gauge in it. */
private const val ROW_HEIGHT = 96f
private const val GAUGE_WIDTH = 104f

/** What the times and the job have of the width for one of a small gauge. */
private const val TIMES = 1.6f
private const val JOB = 3f
private val RowGap = 10.dp

@Composable
internal fun CockpitRow(readings: Readings, fresh: Boolean, onFuel: () -> Unit, onRest: () -> Unit, onTruck: (TruckCard) -> Unit) {
    val visibility = freshVisibility(fresh)
    val gauges = shownInstruments(readings, onFuel)
    val times = readings.restFigures > 0
    CompositionLocalProvider(LocalDashboardStyle provides DashboardStyle.COCKPIT) {
        Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(RowGap)) {
            for (gauge in gauges) {
                val instrument = gauge.instrument
                // A tank has a sign for its unit already; what else it says is in the details.
                val unit = gauge.words.unit?.takeIf { instrument.kind.widget !in Tanks }
                CockpitGauge(gauge.words.figure, unit, gauge.words.description, instrument.alert, instrument.share, instrument.low, instrument.high, gauge.onClick, visibility, Modifier.weight(1f)) { ink, size ->
                    InstrumentGlyph(instrument.kind, readings.electric, ink, size)
                }
            }
            if (readings.showsDamage) Box(Modifier.weight(1f)) { TruckPills(readings, fresh, onTruck, cards = listOf(TruckCard.DAMAGE)) }
            val before = gauges.isNotEmpty() || readings.showsDamage
            if (times) Box(Modifier.weight(TIMES).ruled(before)) { RestPill(readings, fresh, onRest, brief = true) }
            if (readings.showsJob) Box(Modifier.weight(JOB).ruled(before || times)) { JobCard(readings, fresh, { onTruck(TruckCard.JOB) }) }
        }
    }
}

/** A line at the start, to what stands [before] it. */
@Composable
private fun Modifier.ruled(before: Boolean): Modifier {
    if (!before) return this
    val line = Cab.colors.line
    return drawBehind { drawRect(line, size = Size(1.5.dp.toPx(), size.height)) }.padding(start = RowGap)
}

/** A small gauge: an upright scale, dark red where the game warns, with a pointer as high as its [share], and beside it the picture, the [figure] and its unit. */
@Composable
private fun CockpitGauge(
    figure: String,
    unitWord: String?,
    description: String,
    alert: Boolean,
    share: Float?,
    low: Float?,
    high: Float?,
    onClick: (() -> Unit)?,
    visibility: State<Float>,
    modifier: Modifier,
    glyph: @Composable (Color, Dp) -> Unit,
) {
    val shown = animateFloatAsState(share ?: 0f, tween(220), label = "cockpitGauge")
    val lit = if (alert) CockpitRed else CockpitGreen
    BoxWithConstraints(modifier.fillMaxHeight().clip(CockpitShape).pressable(onClick).describedButton(description, onClick).graphicsLayer { alpha = visibility.value }) {
        val unit = minOf(maxWidth / GAUGE_WIDTH, maxHeight / ROW_HEIGHT)
        Row(Modifier.fillMaxSize()) {
            Box(
                Modifier.width(unit * 30).fillMaxHeight().drawBehind {
                    if (share == null) return@drawBehind
                    val u = unit.toPx()
                    val wide = 12 * u
                    drawRect(TapeGround, size = Size(wide, size.height))
                    if (low != null) drawRect(CockpitRedDark, Offset(0f, size.height * (1 - low)), Size(wide, size.height * low))
                    if (high != null) drawRect(CockpitRedDark, size = Size(wide, size.height * (1 - high)))
                    val half = 8 * u
                    val at = (size.height * (1 - shown.value)).coerceIn(half, maxOf(half, size.height - half))
                    val pointer = Path().apply {
                        moveTo(wide, at)
                        lineTo(wide + 13 * u, at - half)
                        lineTo(wide + 13 * u, at + half)
                        close()
                    }
                    drawPath(pointer, lit)
                    drawRect(lit, Offset(0f, at - 1.5f * u), Size(wide, 3 * u))
                },
            )
            Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.SpaceBetween) {
                glyph(if (alert) CockpitRed else Cab.colors.inkQuiet, unit * 28)
                // The sign of a share is its unit here, too.
                val number = if (unitWord == null) figure.trimEnd { !it.isDigit() }.ifEmpty { figure } else figure
                val under = unitWord ?: figure.removePrefix(number).trim()
                val room = this@BoxWithConstraints.maxWidth - unit * 30
                SignText(number, unit * 27, room, lit)
                if (under.isNotEmpty()) SignText(under, maxOf(unit * 15, SmallestWords), room, Cab.colors.inkQuiet, weight = FontWeight.Medium)
            }
        }
    }
}

/** Figures of the trip, one over the other; a press on any opens the details of all. One that is a share of a whole, as the damage, is a small gauge. */
@Composable
internal fun CockpitFigure(figures: List<PillFigure>, description: String, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = freshVisibility(fresh)
    figures.singleOrNull()?.takeIf { it.share != null && it.figure != null }?.let {
        return CockpitGauge(it.figure.orEmpty(), null, description, it.alert, it.share, null, null, onClick, visibility, Modifier, it.glyph)
    }
    BoxWithConstraints(Modifier.fillMaxSize().clip(CockpitShape).pressable(onClick).describedButton(description, onClick)) {
        val unit = maxHeight / ROW_HEIGHT
        val glyph = minOf(unit * 30, maxWidth * 0.22f)
        val gap = glyph * 0.4f
        Column(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }, verticalArrangement = Arrangement.SpaceAround) {
            for (one in figures) Row(horizontalArrangement = Arrangement.spacedBy(gap), verticalAlignment = Alignment.CenterVertically) {
                one.glyph(if (one.alert) CockpitRed else Cab.colors.inkQuiet, glyph)
                if (one.figure != null) SignText(one.figure, unit * 25, this@BoxWithConstraints.maxWidth - glyph - gap, if (one.alert) CockpitRed else Cab.colors.ink)
            }
        }
    }
}

/** The job: what is carried and the [load], over the time left to deliver it and the pay. */
@Composable
internal fun CockpitJob(name: String, pay: String?, time: String?, late: Boolean, load: String?, modifier: Modifier, visibility: State<Float>, glyph: @Composable (Color, Dp) -> Unit) {
    BoxWithConstraints(modifier.fillMaxSize()) {
        val large = minOf(maxHeight / ROW_HEIGHT * 25, maxWidth * 0.09f).coerceAtLeast(SmallestFigure)
        val small = (large * 0.8f).coerceAtLeast(SmallestWords)
        val most = maxWidth * 0.5f
        Column(Modifier.fillMaxSize().graphicsLayer { alpha = visibility.value }, verticalArrangement = Arrangement.SpaceAround) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(large * 0.4f), Alignment.CenterVertically) {
                glyph(Cab.colors.inkQuiet, large * 1.2f)
                Text(name, Modifier.weight(1f), style = dialText(large, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (load != null) Text(load, Modifier.widthIn(max = most), style = dialText(small), color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (time != null || pay != null) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(large * 0.4f), Alignment.CenterVertically) {
                Text(time.orEmpty(), Modifier.weight(1f), style = dialText(small, if (late) FontWeight.Bold else FontWeight.Medium), color = if (late) CockpitRed else Cab.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                // The time gives way, never the pay.
                if (pay != null) Text(pay, style = dialText(large, FontWeight.Bold), color = Cab.colors.ink, maxLines = 1, softWrap = false)
            }
        }
    }
}
