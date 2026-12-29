package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.core.presentation.TripShare
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

/*
 * The trip on the VFD dashboard, straight on its glass: the times left, the damage and the job, with their numbers in segments. The turn and the
 * arrival, on cards over the map, are with those of the other looks (TurnCard.kt, ArrivalCard.kt).
 */

/** A height that grows with the text size, for segments that stand for words. */
@Composable
internal fun segmentHeight(size: TextUnit): Dp = with(LocalDensity.current) { size.toDp() }

/** Figures of the trip, each its picture and the figure in segments. */
@Composable
internal fun VfdFigure(figures: List<PillFigure>, words: String?, description: String, fresh: Boolean, onClick: (() -> Unit)?) {
    val visibility = freshVisibility(fresh)
    val small = LocalSmallOverlay.current
    val height = segmentHeight(if (small) 14.sp else 17.sp)
    FigureRow(
        figures, words,
        Modifier.clip(VfdShape).pressable(onClick).describedButton(description, onClick).heightIn(min = 32.dp).padding(horizontal = if (small) 4.dp else 6.dp).graphicsLayer { alpha = visibility.value },
        gap = if (small) 6.dp else 9.dp,
    ) { one, said ->
        val quiet = if (one.alert) VfdRed else Cab.colors.ink
        one.glyph(quiet, if (small) 18.dp else 22.dp)
        if (one.figure != null) SegmentWords(one.figure, height, if (one.alert) VfdRed else VfdLit, Color.Transparent, quiet = quiet)
        if (said != null) Text(said, style = CabType.caption, color = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The job in two lines: what is carried and the pay, over the time left to deliver it and the [load], or what is still [toDo] in its place. */
@Composable
internal fun VfdJob(name: String, pay: String?, time: String?, late: Boolean, load: String?, toDo: String?, modifier: Modifier, visibility: State<Float>, glyph: @Composable (Color, Dp) -> Unit) {
    val height = segmentHeight(17.sp)
    Column(modifier.padding(horizontal = 6.dp, vertical = 8.dp).graphicsLayer { alpha = visibility.value }, Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            glyph(Cab.colors.ink, 22.dp)
            // The name gives way, never the pay.
            Text(name, Modifier.weight(1f), style = CabType.title, color = VfdLit, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (pay != null) SegmentWords(pay, height, VfdLit, Color.Transparent, quiet = Cab.colors.ink)
        }
        if (time != null || load != null || toDo != null) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            if (time != null) SegmentWords(time, height, if (late) VfdRed else VfdLit, Color.Transparent, units = 0.85f, quiet = if (late) VfdRed else Cab.colors.ink)
            if (toDo != null) {
                Text(toDo, Modifier.weight(1f), style = CabType.caption, color = VfdAmber, textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis)
            } else {
                Spacer(Modifier.weight(1f))
                if (load != null) SegmentWords(load, height, VfdLit, Color.Transparent, quiet = Cab.colors.ink)
            }
        }
    }
}

private const val TRIP_BLOCKS = 30

/** The trip as blocks from its start to its end: those driven are lit, and those of the ferries and trains ahead are lower than those of the road. */
@Composable
internal fun VfdTripLine(share: TripShare, modifier: Modifier = Modifier) {
    Spacer(
        modifier.fillMaxWidth().height(7.dp).drawBehind {
            val place = size.width / (TRIP_BLOCKS - 0.25f)
            for (index in 0 until TRIP_BLOCKS) {
                val at = (index + 0.5f) / TRIP_BLOCKS
                val done = at <= share.done
                val water = !done && share.crossings.any { at in it }
                val high = if (water) size.height * 0.4f else size.height
                drawRect(if (done) VfdLit else VfdTrack, Offset(place * index, (size.height - high) / 2), Size(place * 0.75f, high))
            }
        },
    )
}

private val VfdTrack = Color(0xFF17373A)
