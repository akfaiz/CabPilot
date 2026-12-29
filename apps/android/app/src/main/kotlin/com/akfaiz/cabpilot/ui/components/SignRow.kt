package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.DashboardStyle

/*
 * The row along the bottom of the road signs dashboard: the small gauges as the blue signs of services along a motorway, the times
 * left and the damage on blue plates, and the job on a yellow one. What is wrong turns its sign red.
 */

private val SignBlue = Color(0xFF0A4DA2)
private val SignBlueDark = Color(0xFF083870)
private val SignAlert = Color(0xFFC4161F)
private val SignAlertDark = Color(0xFF830C13)
private val SignYellow = Color(0xFFFFCD00)
private val LateOnYellow = Color(0xFFA30F18)
private val WarnMark = Color(0xFFFF8A7D)

/** The height the signs are drawn for. */
private const val ROW_HEIGHT = 114f
private val RowGap = 8.dp
private val PlateCorner = 10.dp

/** How wide each is beside the others. All of them together always fill the row. */
private const val SERVICE = 0.91f
private const val TIMES = 1.8f
private const val JOB = 3.2f

/** Whether [SignRow] or [CockpitRow] has anything to show. */
internal fun Readings.hasBottomRow(): Boolean = shownInstruments.isNotEmpty() || restFigures > 0 || showsDamage || showsJob

@Composable
internal fun SignRow(readings: Readings, fresh: Boolean, onFuel: () -> Unit, onRest: () -> Unit, onTruck: (TruckCard) -> Unit) {
    val visibility = freshVisibility(fresh)
    CompositionLocalProvider(LocalDashboardStyle provides DashboardStyle.SIGNS) {
        Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(RowGap)) {
            for (gauge in shownInstruments(readings, onFuel)) ServiceSign(gauge, readings.electric, visibility, Modifier.weight(SERVICE))
            if (readings.showsDamage) Box(Modifier.weight(SERVICE)) { TruckPills(readings, fresh, onTruck, cards = listOf(TruckCard.DAMAGE)) }
            if (readings.restFigures > 0) Box(Modifier.weight(TIMES)) { RestPill(readings, fresh, onRest, brief = true) }
            if (readings.showsJob) Box(Modifier.weight(JOB)) { JobCard(readings, fresh, { onTruck(TruckCard.JOB) }) }
        }
    }
}

/** A small gauge as the sign of a service, with a mark on its bar where the game warns. */
@Composable
private fun ServiceSign(gauge: ShownInstrument, electric: Boolean, visibility: State<Float>, modifier: Modifier) {
    val instrument = gauge.instrument
    ServiceSign(
        gauge.words.figure,
        // A tank has a sign for its unit already; what else it says is in the details.
        gauge.words.unit?.takeIf { instrument.kind.widget !in Tanks },
        gauge.words.description, instrument.alert, instrument.share, listOfNotNull(instrument.low, instrument.high), gauge.onClick, visibility, modifier,
    ) { ink, size -> InstrumentGlyph(instrument.kind, electric, ink, size) }
}

/** The sign of a service along a motorway: the picture in black on white, the [figure] and, of a whole, a bar as full as its [share] with [marks] on it. */
@Composable
private fun ServiceSign(
    figure: String,
    unitWord: String?,
    description: String,
    alert: Boolean,
    share: Float?,
    marks: List<Float>,
    onClick: (() -> Unit)?,
    visibility: State<Float>,
    modifier: Modifier,
    glyph: @Composable (Color, Dp) -> Unit,
) {
    val full = animateFloatAsState(share ?: 0f, tween(220), label = "serviceBar")
    BoxWithConstraints(modifier.fillMaxHeight().clip(RoundedCornerShape(PlateCorner)).background(if (alert) SignAlert else SignBlue).pressable(onClick).describedButton(description, onClick)) {
        val high = maxHeight / ROW_HEIGHT
        val unit = minOf(high, maxWidth / (ROW_HEIGHT * SERVICE))
        val room = maxWidth - unit * 14
        Column(Modifier.fillMaxSize().padding(horizontal = unit * 7, vertical = high * 8).graphicsLayer { alpha = visibility.value }, horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.fillMaxWidth().height(high * 48).background(Color.White, RoundedCornerShape(unit * 6)), contentAlignment = Alignment.Center) {
                glyph(if (alert) SignAlert else SignBlack, unit * 34)
            }
            val whole = textWidth(figure, dialText(unit * 28, FontWeight.Bold)) + if (unitWord == null) 0.dp else unit * 4 + textWidth(unitWord, dialText(unit * 17, FontWeight.SemiBold))
            val fit = if (whole > room && whole > 0.dp) unit * (room / whole) * 0.97f else unit
            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                Row(horizontalArrangement = Arrangement.spacedBy(fit * 4)) {
                    Text(figure, Modifier.alignByBaseline(), style = dialText(fit * 28, FontWeight.Bold), color = Color.White, maxLines = 1, softWrap = false)
                    if (unitWord != null) Text(unitWord, Modifier.alignByBaseline(), style = dialText(fit * 17, FontWeight.SemiBold), color = Color.White, maxLines = 1, softWrap = false)
                }
            }
            val track = if (alert) SignAlertDark else SignBlueDark
            val mark = if (alert) SignYellow else WarnMark
            Spacer(
                Modifier.fillMaxWidth().height(high * 13).drawBehind {
                    if (share == null) return@drawBehind
                    val line = size.height * 0.54f
                    val top = (size.height - line) / 2
                    val corner = CornerRadius(line * 0.3f)
                    drawRoundRect(track, Offset(0f, top), Size(size.width, line), corner)
                    drawRoundRect(Color.White, Offset(0f, top), Size(size.width * full.value.coerceIn(0f, 1f), line), corner)
                    val wide = 3.5.dp.toPx() * high.value.coerceAtMost(1f)
                    for (at in marks) drawRect(mark, Offset((size.width * at - wide / 2).coerceIn(0f, (size.width - wide).coerceAtLeast(0f)), 0f), Size(wide, size.height))
                },
            )
        }
    }
}

/** Figures of the trip, each on a blue sign of its own under the other; a press on any opens the details of all. One that is a share of a whole, as the damage, is a [ServiceSign]. */
@Composable
internal fun SignFigure(figures: List<PillFigure>, description: String, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = freshVisibility(fresh)
    figures.singleOrNull()?.takeIf { it.share != null && it.figure != null }?.let {
        return ServiceSign(it.figure.orEmpty(), null, description, it.alert, it.share, emptyList(), onClick, visibility, Modifier, it.glyph)
    }
    val shape = RoundedCornerShape(PlateCorner)
    Column(Modifier.fillMaxSize().clip(shape).pressable(onClick).describedButton(description, onClick), verticalArrangement = Arrangement.spacedBy(5.dp)) {
        for (one in figures) BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().background(if (one.alert) SignAlert else SignBlue, shape), contentAlignment = Alignment.Center) {
            val side = minOf(maxHeight * 0.24f, maxWidth * 0.07f, 14.dp)
            val glyph = minOf(maxHeight * 0.66f, maxWidth * 0.24f, 38.dp)
            val size = minOf(maxHeight * 0.52f, 30.dp)
            val room = maxWidth - glyph - side * 3
            Row(Modifier.graphicsLayer { alpha = visibility.value }, Arrangement.spacedBy(side), Alignment.CenterVertically) {
                one.glyph(Color.White, glyph)
                if (one.figure != null) SignText(one.figure, size, room, Color.White)
            }
        }
    }
}

/** The job on the yellow of a sign for a diversion: what is carried and the pay, over the time left to deliver it and the [load]. */
@Composable
internal fun SignJob(name: String, pay: String?, time: String?, late: Boolean, load: String?, modifier: Modifier, onClick: () -> Unit, visibility: State<Float>, glyph: @Composable (Color, Dp) -> Unit) {
    BoxWithConstraints(modifier.fillMaxSize().sign(SignYellow, SignBlack, PlateCorner).pressable(onClick)) {
        val high = maxHeight / ROW_HEIGHT
        val large = minOf(high * 28, maxWidth * 0.09f).coerceAtLeast(SmallestFigure)
        val small = large * 0.84f
        Column(
            Modifier.fillMaxSize().padding(horizontal = (high * 20).coerceAtLeast(SignLineInset * 2), vertical = high * 10).graphicsLayer { alpha = visibility.value },
            verticalArrangement = Arrangement.SpaceEvenly,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(large * 0.4f)) {
                glyph(SignBlack, large * 1.15f)
                // The name gives way, never the pay.
                Text(name, Modifier.weight(1f), style = dialText(large, FontWeight.Bold), color = SignBlack, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (pay != null) Text(pay, style = dialText(large * 0.92f, FontWeight.SemiBold), color = SignBlack, maxLines = 1, softWrap = false)
            }
            if (time != null || load != null) Row(horizontalArrangement = Arrangement.spacedBy(small * 0.5f)) {
                if (time != null) Text(time, style = dialText(small, if (late) FontWeight.Bold else FontWeight.SemiBold), color = if (late) LateOnYellow else SignBlack, maxLines = 1, softWrap = false)
                if (load != null) Text(load, Modifier.weight(1f), style = dialText(small, FontWeight.SemiBold), color = SignBlack, textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
