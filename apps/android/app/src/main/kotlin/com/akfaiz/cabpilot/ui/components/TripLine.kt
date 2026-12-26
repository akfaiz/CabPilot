package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.TripShare
import com.akfaiz.cabpilot.core.presentation.WayLength
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

/**
 * The trip as a line from its start to its end, with the truck where it is: what is driven in the accent, the road ahead
 * plain, and the ferries and trains ahead dotted. What it shows is said in words by the card it is on.
 */
@Composable
internal fun TripLine(share: TripShare, modifier: Modifier = Modifier) {
    val done = Cab.colors.accent
    val road = Cab.colors.inkQuiet.copy(alpha = 0.32f)
    val water = Cab.colors.inkQuiet.copy(alpha = 0.8f)
    val ink = Cab.colors.ink
    val card = Cab.colors.card
    Canvas(modifier.fillMaxWidth().height(18.dp)) {
        val thick = 5.dp.toPx()
        val y = size.height / 2
        val ring = 4.5.dp.toPx()
        val start = 8.dp.toPx()
        val end = size.width - ring - 1.5.dp.toPx()
        fun x(at: Float) = start + (end - start) * at
        val truck = x(share.done)
        fun line(from: Float, to: Float, color: Color) {
            // Round ends reach over what they join.
            if (to - from > thick) drawLine(color, Offset(from + thick / 2, y), Offset(to - thick / 2, y), thick, StrokeCap.Round)
        }
        var at = truck
        for (crossing in share.crossings) {
            val from = maxOf(x(crossing.start), at)
            val to = x(crossing.endInclusive)
            if (to - from <= thick) continue
            line(at, from, road)
            val dots = PathEffect.dashPathEffect(floatArrayOf(0.1f, 8.dp.toPx()))
            // Clear of the ring, where the trip ends on the water.
            drawLine(water, Offset(from + thick, y), Offset(minOf(to - thick / 2, end - ring - thick), y), 4.dp.toPx(), StrokeCap.Round, dots)
            at = to
        }
        line(at, end - ring, road)
        drawLine(done, Offset(thick / 2, y), Offset(truck, y), thick, StrokeCap.Round)
        drawCircle(card, ring, Offset(end, y))
        drawCircle(ink, ring, Offset(end, y), style = Stroke(2.5.dp.toPx()))
        val arrow = Path().apply {
            moveTo((-7).dp.toPx(), (-7).dp.toPx())
            lineTo(8.dp.toPx(), 0f)
            lineTo((-7).dp.toPx(), 7.dp.toPx())
            lineTo((-3.5f).dp.toPx(), 0f)
            close()
        }
        translate(truck, y) {
            drawPath(arrow, card, style = Stroke(4.dp.toPx(), join = StrokeJoin.Round))
            drawPath(arrow, done)
        }
    }
}

/** How far it is, the road, the ferries and the trains each with its picture; [named], with its name too. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WayFigures(way: WayLength, small: Boolean, named: Boolean, modifier: Modifier = Modifier) {
    val ink = Cab.colors.inkQuiet
    val size = if (small) 16.dp else 18.dp
    val style = if (small) CabType.caption else CabType.label
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(if (named) 14.dp else 18.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        @Composable
        fun Part(meters: Float, name: Int, glyph: @Composable () -> Unit) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                glyph()
                Text(distanceWords(meters).let { if (named) stringResource(name, it) else it }, style = style, maxLines = 1, softWrap = false)
            }
        }
        // All of the way may be on the water.
        if (way.roadM > 0f || !way.crosses) Part(way.roadM, R.string.nav_part_road) { MapIcon(R.drawable.ic_road, ink, size) }
        if (way.ferryM > 0f) Part(way.ferryM, R.string.nav_part_ferry) { MapIcon(R.drawable.ic_ferry, ink, size) }
        if (way.trainM > 0f) Part(way.trainM, R.string.nav_part_train) { MapIcon(R.drawable.ic_train, ink, size) }
        if (way.crossingM > 0f) Part(way.crossingM, R.string.nav_part_crossing) { MapIcon(R.drawable.ic_ferry, ink, size) }
    }
}
