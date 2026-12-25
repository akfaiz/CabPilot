package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.progressSemantics
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes

private val BarHeight = 8.dp

/** How far something has come, 0 to 1; a [mark] stands across it at a share that matters. */
@Composable
fun ProgressBar(progress: () -> Float, modifier: Modifier = Modifier, color: Color = Cab.colors.accent, mark: Float? = null) {
    val track = Cab.colors.soft
    val ink = Cab.colors.ink
    Canvas(modifier.fillMaxWidth().height(BarHeight).progressSemantics(progress().coerceIn(0f, 1f))) {
        val round = CornerRadius(size.height / 2)
        drawRoundRect(track, cornerRadius = round)
        val done = size.width * progress().coerceIn(0f, 1f)
        if (done > 0f) drawRoundRect(color, size = Size(maxOf(done, size.height), size.height), cornerRadius = round)
        if (mark != null) {
            val at = size.width * mark.coerceIn(0f, 1f)
            drawLine(ink, Offset(at, 0f), Offset(at, size.height), strokeWidth = 2.dp.toPx())
        }
    }
}

/** Something is being waited for, for as long as it takes: a stretch of teal that travels along the track. */
@Composable
fun BusyBar(modifier: Modifier = Modifier) {
    val track = Cab.colors.soft
    val fill = Cab.colors.accent
    val travel = rememberInfiniteTransition(label = "busyBar")
    val at by travel.animateFloat(0f, 1f, infiniteRepeatable(tween(1300, easing = FastOutSlowInEasing)), label = "busyBarAt")
    Canvas(modifier.fillMaxWidth().height(BarHeight).clip(CabShapes.pill).progressSemantics()) {
        drawRect(track)
        val length = size.width * 0.35f
        drawRoundRect(fill, topLeft = Offset((size.width + length) * at - length, 0f), size = Size(length, size.height), cornerRadius = CornerRadius(size.height / 2))
    }
}

/** The same beside a line of words: a turning ring. */
@Composable
fun BusyRing(modifier: Modifier = Modifier) {
    val track = Cab.colors.line
    val fill = Cab.colors.accent
    val turning = rememberInfiniteTransition(label = "busyRing")
    val degrees by turning.animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), label = "busyRingAt")
    Canvas(modifier.size(28.dp).progressSemantics()) {
        val line = 3.5.dp.toPx()
        val box = Size(size.width - line, size.height - line)
        drawArc(track, 0f, 360f, useCenter = false, topLeft = Offset(line / 2, line / 2), size = box, style = Stroke(line))
        drawArc(fill, degrees, 90f, useCenter = false, topLeft = Offset(line / 2, line / 2), size = box, style = Stroke(line, cap = StrokeCap.Round))
    }
}
