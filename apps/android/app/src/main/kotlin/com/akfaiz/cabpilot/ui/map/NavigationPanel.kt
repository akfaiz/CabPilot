package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.PlaceSearchState
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.ui.components.BusyBar
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.Field
import com.akfaiz.cabpilot.ui.components.FuelGlyph
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.RepairGlyph
import com.akfaiz.cabpilot.ui.components.RestGlyph
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SearchGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.distanceWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType

/** The longest search the PC takes. */
private const val MAX_QUERY = 64

/** How wide the panel is beside the map on a wide screen; on a narrow one it takes the whole width. */
val NavigationPanelWidth: Dp = 380.dp

/**
 * Where to drive, apart from the job, in a panel down the right edge of the map as in a maps app: the nearest fuel,
 * rest area or repair service, and a city or company found by name. It chooses nothing itself: what the driver taps
 * is shown on the map, with a popup that leads there ([onPick], [onFindStop]). [canAsk] is false while the PC cannot
 * answer; the panel then says so. [busy] is while the PC looks for the nearest stops. One list, so a short screen
 * with the keyboard up can still scroll to everything.
 */
@Composable
fun NavigationPanel(
    search: PlaceSearchState,
    canAsk: Boolean,
    busy: Boolean,
    onSearch: (query: String) -> Unit,
    onPick: (FoundPlace) -> Unit,
    onFindStop: (StopKind) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val query = rememberTextFieldState()
    BackHandler(onBack = onDismiss)
    val focus = LocalFocusManager.current
    val submit = {
        if (canAsk) {
            focus.clearFocus()
            onSearch(query.text.toString())
        }
    }
    Panel(modifier.imePadding(), elevation = OverlayElevation) {
        LazyColumn(
            contentPadding = PaddingValues(start = 16.dp, top = 12.dp, end = 16.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.nav_panel_title), style = CabType.title, modifier = Modifier.weight(1f).semantics { heading() })
                    GlyphButton(stringResource(R.string.nav_panel_close), onDismiss) { CloseGlyph(it) }
                }
            }
            if (!canAsk) {
                item { Text(stringResource(R.string.nav_panel_unavailable), color = Cab.colors.inkQuiet) }
            }
            item {
                Field(
                    state = query,
                    label = stringResource(R.string.nav_search_field),
                    enabled = canAsk,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    limit = { if (length > MAX_QUERY) replace(MAX_QUERY, length, "") },
                    onKeyboardAction = { submit() },
                    trailing = {
                        GlyphButton(stringResource(R.string.nav_search_action), submit, Modifier.padding(end = 6.dp), enabled = canAsk, color = Cab.colors.accent) { SearchGlyph(it, 24.dp) }
                    },
                )
            }
            item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.nav_nearest), style = CabType.label)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        for (kind in StopKind.entries) {
                            NearestChip(kind, enabled = canAsk && !busy, modifier = Modifier.weight(1f)) { onFindStop(kind) }
                        }
                    }
                }
            }
            if (search.searching || busy) {
                item { BusyBar() }
            }
            search.problem?.let { problem -> item { Problem(problem) } }
            if (search.places?.isEmpty() == true) {
                item { Text(stringResource(R.string.nav_search_nothing), color = Cab.colors.inkQuiet) }
            }
            val places = search.places.orEmpty()
            itemsIndexed(places) { index, place ->
                Column {
                    if (index > 0) RowLine()
                    PlaceRow(place, enabled = canAsk) { onPick(place) }
                }
            }
        }
    }
}

/** One kind of nearest stop: its picture over its name. */
@Composable
private fun NearestChip(kind: StopKind, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val words = stringResource(
        when (kind) {
            StopKind.FUEL -> R.string.nav_nearest_fuel
            StopKind.REST -> R.string.nav_nearest_rest
            StopKind.REPAIR -> R.string.nav_nearest_repair
        },
    )
    val ink = Cab.colors.onAccentSoft
    Column(
        modifier.alpha(if (enabled) 1f else 0.42f).clip(CabShapes.button).background(Cab.colors.accentSoft)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick).heightIn(min = 76.dp).padding(horizontal = 6.dp, vertical = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
    ) {
        when (kind) {
            StopKind.FUEL -> FuelGlyph(ink)
            StopKind.REST -> RestGlyph(ink)
            StopKind.REPAIR -> RepairGlyph(ink)
        }
        Text(words, maxLines = 1, overflow = TextOverflow.Ellipsis, style = CabType.label, color = ink)
    }
}

/** One result: what it is called, then its city and how far off it is. */
@Composable
private fun PlaceRow(place: FoundPlace, enabled: Boolean, onClick: () -> Unit) {
    val far = place.distanceM?.let { stringResource(R.string.nav_straight_distance, distanceWords(it)) }
    val city = place.city
    val below = if (city != null && far != null) stringResource(R.string.nav_summary, city, far) else city ?: far
    Column(
        Modifier.fillMaxWidth().clip(CabShapes.inner).clickable(enabled = enabled, role = Role.Button, onClick = onClick).heightIn(min = 60.dp).padding(horizontal = 4.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(place.name, style = CabType.heading, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (below != null) Text(below, style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
