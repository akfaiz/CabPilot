package com.akfaiz.cabpilot.ui.map

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.CheckpointsAnswer
import com.akfaiz.cabpilot.connection.PlaceSearchState
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.PlaceKind
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.BackGlyph
import com.akfaiz.cabpilot.ui.components.BusyBar
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.Field
import com.akfaiz.cabpilot.ui.components.GlyphButton
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.OverlayElevation
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.PlaceGlyph
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.StopGlyph
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SearchGlyph
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.farWords
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType

/** The longest search the PC takes. */
private const val MAX_QUERY = 64

/** How wide the panel is beside the map on a wide screen; on a narrow one it takes the whole width. */
val NavigationPanelWidth: Dp = 380.dp

/**
 * Where to drive, apart from the job, in a panel down the right edge of the map as in a maps app: the nearest fuel,
 * rest place, repair service or garage, and a city or company found by name. It chooses nothing itself: what the driver taps
 * is shown on the map, with a popup that leads there ([onPick], [onFindStop]). Only the checkpoints the driver put on the
 * in-game map are led to at once ([onCheckpoints]), for they were chosen there. [canAsk] is false while the PC cannot
 * answer; the panel then says so. [busy] is while the PC looks for the nearest stops. The search stays at the top, and
 * what it found takes the place of the nearest stops until it is cleared ([onClear]). It comes back with its words when
 * the panel is opened again. A [narrow] panel, beside the dashboard's map, has one button in its search, to look or to
 * clear what was found, and the names of the stops under their pictures.
 */
@Composable
fun NavigationPanel(
    search: PlaceSearchState,
    canAsk: Boolean,
    busy: Boolean,
    onSearch: (query: String) -> Unit,
    onPick: (FoundPlace) -> Unit,
    onFindStop: (StopKind) -> Unit,
    /** What came of the last [onCheckpoints], if there is something to say of it here. */
    checkpoints: CheckpointsAnswer?,
    onCheckpoints: () -> Unit,
    onClear: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    narrow: Boolean = false,
) {
    val query = rememberTextFieldState(search.query)
    val title = stringResource(R.string.nav_panel_title)
    // However the words went, by the button or the keyboard, what they found goes with them.
    val empty = query.text.isEmpty()
    LaunchedEffect(empty) { if (empty && search != PlaceSearchState()) onClear() }
    BackHandler(onBack = onDismiss)
    val focus = LocalFocusManager.current
    val submit = {
        if (canAsk) {
            focus.clearFocus()
            onSearch(query.text.toString())
        }
    }
    Panel(modifier.imePadding().semantics { paneTitle = title }, elevation = OverlayElevation) {
        Column {
            Row(Modifier.padding(start = 6.dp, top = 12.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                GlyphButton(stringResource(R.string.nav_panel_close), onDismiss) { BackGlyph(it) }
                Field(
                    state = query,
                    label = stringResource(R.string.nav_search_field),
                    modifier = Modifier.weight(1f),
                    enabled = canAsk,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    limit = { if (length > MAX_QUERY) replace(MAX_QUERY, length, "") },
                    onKeyboardAction = { submit() },
                    trailing = {
                        Row(Modifier.padding(end = 6.dp)) {
                            // What the words found is there: the next thing to do with them is to put them away.
                            val found = search.places != null && query.text.contentEquals(search.query)
                            if (!empty && (!narrow || found)) GlyphButton(stringResource(R.string.nav_search_clear), { query.clearText() }, color = Cab.colors.inkQuiet) { CloseGlyph(it) }
                            if (!narrow || empty || !found) GlyphButton(stringResource(R.string.nav_search_action), submit, enabled = canAsk, color = Cab.colors.accent) { SearchGlyph(it, 24.dp) }
                        }
                    },
                )
            }
            val places = search.places.orEmpty()
            LazyColumn(
                Modifier.weight(1f, fill = false),
                contentPadding = PaddingValues(start = 16.dp, top = if (places.isEmpty()) 14.dp else 4.dp, end = 16.dp, bottom = if (places.isEmpty()) 16.dp else 6.dp),
                // The results are parted by their lines; everything else by room.
                verticalArrangement = Arrangement.spacedBy(if (places.isEmpty()) 14.dp else 0.dp),
            ) {
                if (!canAsk) {
                    item { Text(stringResource(R.string.nav_panel_unavailable), color = Cab.colors.inkQuiet) }
                }
                if (search.searching || busy) {
                    item { BusyBar() }
                }
                search.problem?.let { problem -> item { Problem(problem) } }
                if (search.places?.isEmpty() == true) {
                    item { Text(stringResource(R.string.nav_search_nothing), color = Cab.colors.inkQuiet) }
                }
                if (places.isEmpty() && !search.searching) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(stringResource(R.string.nav_nearest), style = CabType.label)
                            // Two to a row, so each name stands whole beside its picture.
                            for (pair in StopKind.entries.chunked(2)) {
                                Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    for (kind in pair) {
                                        NearestChip(kind, enabled = canAsk && !busy, stacked = narrow, modifier = Modifier.weight(1f).fillMaxHeight()) { onFindStop(kind) }
                                    }
                                }
                            }
                        }
                    }
                }
                if (places.isEmpty() && !search.searching) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(stringResource(R.string.nav_checkpoints_title), style = CabType.label)
                            when (checkpoints) {
                                is CheckpointsAnswer.Problem -> Problem(checkpoints.words)
                                is CheckpointsAnswer.Led -> Text(checkpoints.words.asString())
                                null -> {}
                            }
                            ActionButton(stringResource(R.string.nav_checkpoints_use), onCheckpoints, Modifier.fillMaxWidth(), kind = ActionKind.QUIET, enabled = canAsk && !busy, snug = narrow) { PlaceGlyph(it, 24.dp) }
                            Text(stringResource(R.string.nav_checkpoints_note), style = CabType.note, color = Cab.colors.inkQuiet)
                        }
                    }
                }
                // No key: with one, the list would stay at the place it showed when other results come, instead of at the first.
                itemsIndexed(places, contentType = { _, _ -> "place" }) { index, place ->
                    Column {
                        if (index > 0) RowLine()
                        PlaceRow(place, enabled = canAsk) { onPick(place) }
                    }
                }
            }
        }
    }
}

/** One kind of nearest stop: its picture and its name, as the popup over one calls it. */
@Composable
private fun NearestChip(kind: StopKind, enabled: Boolean, stacked: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val ink = Cab.colors.onAccentSoft
    val face = modifier.alpha(if (enabled) 1f else 0.42f).clip(CabShapes.button).background(Cab.colors.accentSoft)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick).heightIn(min = 60.dp).padding(horizontal = if (stacked) 6.dp else 14.dp, vertical = 8.dp)
    // Larger than the cards' words, they would be cut.
    val name = @Composable { HudScale { Text(stringResource(stopName(kind)), maxLines = 2, overflow = TextOverflow.Ellipsis, style = CabType.label, color = ink, textAlign = if (stacked) TextAlign.Center else TextAlign.Start) } }
    if (stacked) {
        Column(face, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically)) {
            StopGlyph(kind, ink, 24.dp)
            name()
        }
    } else {
        Row(face, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            StopGlyph(kind, ink, 24.dp)
            name()
        }
    }
}

/** What to call a [kind] of place; null for a city, a depot or one this app does not know. */
internal fun placeKindName(kind: PlaceKind?): Int? = when (kind) {
    PlaceKind.DEALER -> R.string.place_kind_dealer
    PlaceKind.LANDMARK -> R.string.place_kind_landmark
    PlaceKind.UNKNOWN, null -> null
}

/** One result: what it is called, then what it is, its city and how far it is by road and by ferry. */
@Composable
private fun PlaceRow(place: FoundPlace, enabled: Boolean, onClick: () -> Unit) {
    val far = place.way?.let { farWords(it) }
    val kind = placeKindName(place.kind)?.let { stringResource(it) }
    val below = listOfNotNull(kind, place.city, far).reduceOrNull { all, next -> stringResource(R.string.nav_summary, all, next) }
    Column(
        Modifier.fillMaxWidth().clip(CabShapes.inner).clickable(enabled = enabled, role = Role.Button, onClick = onClick).heightIn(min = 60.dp).padding(horizontal = 4.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(place.name, style = CabType.heading, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (below != null) Text(below, style = CabType.note, color = Cab.colors.inkQuiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}
