package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.MAX_VIAS
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewItem
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.DirectionsGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.NextGlyph
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.PreviousGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.durationWords
import com.akfaiz.cabpilot.ui.components.farWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType

/** Up to this text size a word of each button fits in half of the popup; beyond it they stand one over the other. */
private const val SharedRowMaxFontScale = 1.3f

/** How far the popup stands clear of its pin, and of the edges of the screen. */
private val PinGap = 20.dp
private val EdgeGap = 8.dp

/**
 * The popup over the pin of the place being looked at: what it is, how far, a button to lead there, and, when
 * there are several places (the nearest stops), a way to step between them. It covers the whole map and places the
 * card itself, above the pin at [anchor] (pixels on the map) or below it where there is no room above, and shows
 * nothing while the pin is off the screen. It keeps out of the [clear] dp on the right, where buttons stand. [anchor] is read while placing, so a moving map moves the card without
 * recomposing it. [onAddStop] is there while the truck is led somewhere: it stops here on the way, unless there are as
 * many stops as there can be ([stopsFull]). On the way to a job's destination it comes first ([stopFirst]): the job is
 * still to be delivered, and leading here instead would leave it.
 */
@Composable
fun PlacePopup(
    preview: PlacePreview,
    anchor: () -> Offset?,
    canNavigate: Boolean,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onNavigate: () -> Unit,
    onAddStop: (() -> Unit)?,
    stopsFull: Boolean,
    stopFirst: Boolean,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    clear: Dp = 0.dp,
) {
    val edge = with(LocalDensity.current) { EdgeGap.roundToPx() }
    val gap = with(LocalDensity.current) { PinGap.roundToPx() }
    Layout(
        content = { PopupCard(preview, canNavigate, onPrevious, onNext, onNavigate, onAddStop, stopsFull, stopFirst, onClose) },
        modifier = modifier.fillMaxSize(),
    ) { measurables, constraints ->
        val right = constraints.maxWidth - clear.roundToPx() - edge
        val card = measurables.single().measure(constraints.copy(minWidth = 0, maxWidth = (right - edge).coerceAtLeast(0), minHeight = 0))
        layout(constraints.maxWidth, constraints.maxHeight) {
            val at = anchor() ?: return@layout
            val onScreen = at.x in 0f..constraints.maxWidth.toFloat() && at.y in 0f..constraints.maxHeight.toFloat()
            if (!onScreen) return@layout
            val left = (at.x - card.width / 2f).toInt().coerceIn(edge, maxOf(edge, right - card.width))
            val above = (at.y - gap - card.height).toInt()
            card.place(left, if (above >= edge) above else (at.y + gap).toInt())
        }
    }
}

@Composable
private fun PopupCard(
    preview: PlacePreview,
    canNavigate: Boolean,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onNavigate: () -> Unit,
    onAddStop: (() -> Unit)?,
    stopsFull: Boolean,
    stopFirst: Boolean,
    onClose: () -> Unit,
) {
    val item = preview.current
    val (area, below) = whereWords(item)
    val closeWords = stringResource(R.string.nav_panel_close)
    val title = titleOf(item)
    Panel(Modifier.widthIn(max = 364.dp), elevation = OverlayElevation) {
        Column(Modifier.padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f).padding(start = 18.dp, top = 16.dp).animateContentSize(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(title, style = CabType.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    // Where it is: the city and country, ahead of the distances, as an address comes first.
                    if (area != null) Text(area, style = CabType.note, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (below != null) Text(below, style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                GlyphButton(closeWords, onClose, Modifier.padding(top = 6.dp, end = 6.dp), color = Cab.colors.inkQuiet) { CloseGlyph(it) }
            }
            val several = preview.items.size > 1
            if (onAddStop == null) {
                Row(Modifier.padding(start = 18.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    ActionButton(stringResource(R.string.place_preview_navigate), onNavigate, Modifier.weight(1f, fill = false), enabled = canNavigate) { DirectionsGlyph(it) }
                    if (several) PlaceStepper(preview, onPrevious, onNext, Modifier.padding(start = 6.dp))
                }
            } else {
                // Two things to do with the place share the row, without pictures for their words; stepping has its own.
                if (several) PlaceStepper(preview, onPrevious, onNext, Modifier.align(Alignment.CenterHorizontally))
                val actions: @Composable (Modifier) -> Unit = { PlaceActions(canNavigate, onNavigate, onAddStop, stopsFull, stopFirst, it) }
                if (LocalDensity.current.fontScale > SharedRowMaxFontScale) {
                    Column(Modifier.padding(horizontal = 18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { actions(Modifier.fillMaxWidth()) }
                } else {
                    Row(Modifier.padding(horizontal = 18.dp).height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        actions(Modifier.weight(1f).fillMaxHeight())
                    }
                }
            }
        }
    }
}

/**
 * What the popup says and does, as a low card as wide as its room: for the bottom of the dashboard's map, where the pin
 * and the next turn have to stay in sight over it, and for under the search panel, beside the map. Where there is little height it is [brief]: how far the place is, but
 * not the city it is near.
 */
@Composable
fun PlaceStrip(
    preview: PlacePreview,
    canNavigate: Boolean,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onNavigate: () -> Unit,
    onAddStop: (() -> Unit)?,
    stopsFull: Boolean,
    stopFirst: Boolean,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    brief: Boolean = false,
) {
    val item = preview.current
    val (area, below) = whereWords(item)
    val several = preview.items.size > 1
    val about: @Composable (Modifier) -> Unit = { aboutModifier ->
        Column(aboutModifier.animateContentSize()) {
            if (!several) Text(titleOf(item), style = CabType.heading, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (area != null && !brief) Text(area, style = CabType.caption, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (below != null) Text(below, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
    Panel(modifier.fillMaxWidth(), shape = CabShapes.button, elevation = OverlayElevation) {
        Column(Modifier.padding(bottom = 10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // The close button's row is shared with stepping between the places or, for a single one, with what it is.
            Row(verticalAlignment = Alignment.Top) {
                if (several) PlaceStepper(preview, onPrevious, onNext, Modifier.weight(1f), title = titleOf(item)) else about(Modifier.weight(1f).padding(start = 12.dp, top = 10.dp))
                GlyphButton(stringResource(R.string.nav_panel_close), onClose, color = Cab.colors.inkQuiet) { CloseGlyph(it) }
            }
            if (several) about(Modifier.padding(horizontal = 12.dp))
            Row(Modifier.padding(horizontal = 10.dp).height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PlaceActions(canNavigate, onNavigate, onAddStop, stopsFull, stopFirst, Modifier.weight(1f).fillMaxHeight(), snug = true)
            }
        }
    }
}

/** Steps between the places found, with which of them this is, under its [title] where that is not said elsewhere. */
@Composable
private fun PlaceStepper(preview: PlacePreview, onPrevious: () -> Unit, onNext: () -> Unit, modifier: Modifier = Modifier, title: String? = null) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        GlyphButton(stringResource(R.string.place_preview_previous), onPrevious, enabled = preview.hasPrevious) { PreviousGlyph(it) }
        val position = stringResource(R.string.place_preview_position, preview.index + 1, preview.items.size)
        if (title == null) {
            Text(position, style = CabType.caption, maxLines = 1, softWrap = false)
        } else {
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(title, style = CabType.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(position, style = CabType.caption, color = Cab.colors.inkQuiet, maxLines = 1, softWrap = false)
            }
        }
        GlyphButton(stringResource(R.string.place_preview_next), onNext, enabled = preview.hasNext) { NextGlyph(it) }
    }
}

/** Leading to the place and, on the way somewhere, stopping there: a button each, sized by [modifier], the first to be offered in color. */
@Composable
private fun PlaceActions(canNavigate: Boolean, onNavigate: () -> Unit, onAddStop: (() -> Unit)?, stopsFull: Boolean, stopFirst: Boolean, modifier: Modifier = Modifier, snug: Boolean = false) {
    // One that cannot be pressed is not the one to offer first.
    val stopLeads = onAddStop != null && stopFirst && !stopsFull
    val navigate = @Composable {
        ActionButton(stringResource(R.string.place_preview_navigate), onNavigate, modifier, kind = if (stopLeads) ActionKind.QUIET else ActionKind.PRIMARY, enabled = canNavigate, snug = snug)
    }
    if (!stopLeads) navigate()
    if (onAddStop != null) {
        val words = if (stopsFull) stringResource(R.string.nav_stops_full, MAX_VIAS) else stringResource(R.string.place_preview_add_stop)
        ActionButton(words, onAddStop, modifier, kind = if (stopLeads) ActionKind.PRIMARY else ActionKind.QUIET, enabled = canNavigate && !stopsFull, snug = snug)
    }
    if (stopLeads) navigate()
}

/** Where a place is: the city it is near, null for one that has a city of its own or is not known yet, and then how far it is. */
@Composable
private fun whereWords(item: PreviewItem): Pair<String?, String?> {
    val far = item.way?.let { farWords(it) }
    // With a ferry on the way not all of the time is spent driving.
    val time = (item.subject as? PreviewSubject.Stop)?.let {
        val long = durationWords(it.timeS)
        if ((item.way?.ferryM ?: 0f) > 0f) long else stringResource(R.string.place_preview_drive, long)
    }
    val city = (item.subject as? PreviewSubject.Named)?.city
    val area = item.near?.let { near ->
        val place = near.country?.let { stringResource(R.string.place_area_city_country, near.city, it) } ?: near.city
        // How far off the city is could only be told in a straight line, so it is not said.
        stringResource(R.string.place_area_near, place)
    }
    val below = listOfNotNull(city, time, far).reduceOrNull { all, next -> stringResource(R.string.nav_summary, all, next) }
    return area to below
}

/** What a place is called: its own name, or what kind of stop it is, or that it is a pin the driver dropped. */
@Composable
private fun titleOf(item: PreviewItem): String = when (val subject = item.subject) {
    is PreviewSubject.Named -> subject.name
    is PreviewSubject.Stop -> stringResource(stopName(subject.kind))
    PreviewSubject.Point -> stringResource(R.string.place_preview_point)
}

internal fun stopName(kind: StopKind): Int = when (kind) {
    StopKind.FUEL -> R.string.place_stop_fuel
    StopKind.REST -> R.string.place_stop_rest
    StopKind.REPAIR -> R.string.place_stop_repair
    StopKind.GARAGE -> R.string.place_stop_garage
}
