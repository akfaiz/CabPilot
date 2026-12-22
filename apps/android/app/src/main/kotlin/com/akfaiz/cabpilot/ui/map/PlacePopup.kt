package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.presentation.PreviewItem
import com.akfaiz.cabpilot.core.presentation.PreviewSubject
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.DirectionsGlyph
import com.akfaiz.cabpilot.ui.components.NextGlyph
import com.akfaiz.cabpilot.ui.components.OverlayShape
import com.akfaiz.cabpilot.ui.components.PreviousGlyph
import com.akfaiz.cabpilot.ui.components.distanceWords
import com.akfaiz.cabpilot.ui.components.durationWords

/** How far the popup stands clear of its pin, and of the edges of the screen. */
private val PinGap = 20.dp
private val EdgeGap = 8.dp

/** Within this many meters of a city's center a place is said to be near the city; beyond it the distance is given. */
private const val NearCityM = 5_000f

/**
 * The popup over the pin of the place being looked at: what it is, how far, a button to lead there, and, when
 * there are several places (the nearest stops), a way to step between them. It covers the whole map and places the
 * card itself, above the pin at [anchor] (pixels on the map) or below it where there is no room above, and shows
 * nothing while the pin is off the screen. [anchor] is read while placing, so a moving map moves the card without
 * recomposing it.
 */
@Composable
fun PlacePopup(
    preview: PlacePreview,
    anchor: () -> Offset?,
    canNavigate: Boolean,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onNavigate: () -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val edge = with(LocalDensity.current) { EdgeGap.roundToPx() }
    val gap = with(LocalDensity.current) { PinGap.roundToPx() }
    Layout(
        content = { PopupCard(preview, canNavigate, onPrevious, onNext, onNavigate, onClose) },
        modifier = modifier.fillMaxSize(),
    ) { measurables, constraints ->
        val card = measurables.single().measure(constraints.copy(minWidth = 0, minHeight = 0))
        layout(constraints.maxWidth, constraints.maxHeight) {
            val at = anchor() ?: return@layout
            val onScreen = at.x in 0f..constraints.maxWidth.toFloat() && at.y in 0f..constraints.maxHeight.toFloat()
            if (!onScreen) return@layout
            val left = (at.x - card.width / 2f).toInt().coerceIn(edge, maxOf(edge, constraints.maxWidth - card.width - edge))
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
    onClose: () -> Unit,
) {
    val item = preview.current
    val closeWords = stringResource(R.string.nav_panel_close)
    val previousWords = stringResource(R.string.place_preview_previous)
    val nextWords = stringResource(R.string.place_preview_next)
    val title = titleOf(item)
    val straight = item.distanceM?.let { stringResource(R.string.nav_straight_distance, distanceWords(it)) }
    // The time is by road, so it says so and stands apart from the straight-line distance.
    val time = (item.subject as? PreviewSubject.Stop)?.let { stringResource(R.string.place_preview_drive, durationWords(it.timeS)) }
    val city = (item.subject as? PreviewSubject.Named)?.city
    val area = item.near?.let { near ->
        val place = near.country?.let { stringResource(R.string.place_area_city_country, near.city, it) } ?: near.city
        // Under a few kilometers the pin is in the city or at its edge; further out, say how far the city is.
        if (near.distanceM < NearCityM) stringResource(R.string.place_area_near, place)
        else stringResource(R.string.place_area_far, distanceWords(near.distanceM), place)
    }
    val below = listOfNotNull(city, time, straight).reduceOrNull { all, next -> stringResource(R.string.nav_summary, all, next) }
    Surface(shape = OverlayShape, color = MaterialTheme.colorScheme.surface, shadowElevation = 8.dp, modifier = Modifier.widthIn(max = 320.dp)) {
        Column(Modifier.padding(start = 16.dp, top = 8.dp, end = 4.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f).padding(top = 8.dp).animateContentSize()) {
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    // Where it is: the city and country, ahead of the distances, as an address comes first.
                    if (area != null) {
                        Text(area, style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                    if (below != null) {
                        Text(below, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
                IconButton(onClick = onClose, modifier = Modifier.semantics { contentDescription = closeWords }) { CloseGlyph(MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            Row(Modifier.padding(end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(onClick = onNavigate, enabled = canNavigate, shape = OverlayShape, modifier = Modifier.heightIn(min = 48.dp)) {
                    DirectionsGlyph(MaterialTheme.colorScheme.onPrimary)
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(R.string.place_preview_navigate))
                }
                if (preview.items.size > 1) {
                    Spacer(Modifier.weight(1f))
                    IconButton(onClick = onPrevious, enabled = preview.hasPrevious, modifier = Modifier.semantics { contentDescription = previousWords }) { PreviousGlyph(stepColor(preview.hasPrevious)) }
                    Text(
                        stringResource(R.string.place_preview_position, preview.index + 1, preview.items.size),
                        style = MaterialTheme.typography.labelLarge,
                        modifier = Modifier.padding(horizontal = 2.dp),
                    )
                    IconButton(onClick = onNext, enabled = preview.hasNext, modifier = Modifier.semantics { contentDescription = nextWords }) { NextGlyph(stepColor(preview.hasNext)) }
                }
            }
        }
    }
}

@Composable
private fun stepColor(enabled: Boolean) =
    if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)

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
}
