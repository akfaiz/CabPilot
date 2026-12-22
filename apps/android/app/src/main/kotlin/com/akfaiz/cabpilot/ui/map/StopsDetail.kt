package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.DirectionsGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.PlaceGlyph
import com.akfaiz.cabpilot.ui.components.StopGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.durationWords
import com.akfaiz.cabpilot.ui.components.placeWords
import com.akfaiz.cabpilot.ui.components.wayWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

/**
 * What the arrival card is about while there are stops on the way: each of them in order, the first with how far it is,
 * and a button that leaves it out ([onRemove], null while the PC cannot be asked); under them, where the route ends.
 */
@Composable
fun StopsDetail(
    route: RouteOnMap,
    onRemove: ((Long) -> Unit)?,
    onDismiss: () -> Unit,
    right: () -> Int,
    bottom: () -> Int,
    modifier: Modifier = Modifier,
) {
    // Those asked to go: the PC sends the route without them once it has worked it out.
    var going by remember { mutableStateOf(emptySet<Long>()) }
    DetailCard(
        title = stringResource(R.string.stops_detail_title),
        glyph = { color, size -> DirectionsGlyph(color, size) },
        onDismiss = onDismiss,
        right = right,
        bottom = bottom,
        modifier = modifier,
    ) {
        for (stop in route.stops.orEmpty()) {
            val name = stop.label ?: stringResource(R.string.nav_title_user)
            val progress = route.progress.takeIf { stop == route.nextStop }
            val far = route.wayToNextStop.takeIf { progress != null }
            val long = progress?.viaTimeS
            StopLine(
                name = name,
                below = if (far != null && long != null) stringResource(R.string.nav_summary, wayWords(far), durationWords(long)) else null,
                kind = stop.kind,
            ) {
                GlyphButton(
                    stringResource(R.string.stops_detail_remove, name),
                    onClick = {
                        going = going + stop.id
                        onRemove?.invoke(stop.id)
                    },
                    // Under the button that closes the card, whose head has no space at its end.
                    modifier = Modifier.offset(x = 14.dp),
                    enabled = onRemove != null && stop.id !in going,
                    color = Cab.colors.inkQuiet,
                ) { CloseGlyph(it) }
            }
        }
        Row(Modifier.heightIn(min = 36.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            PlaceGlyph(Cab.colors.danger, 20.dp)
            Text(placeWords(route), style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun StopLine(name: String, below: String?, kind: StopKind?, end: @Composable () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        StopGlyph(kind, Cab.colors.accent, 20.dp)
        Column(Modifier.weight(1f)) {
            Text(name, style = CabType.label, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (below != null) Text(below, style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        end()
    }
}
