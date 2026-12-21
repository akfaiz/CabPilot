package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.PlaceSearchState
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.ui.components.CloseGlyph
import com.akfaiz.cabpilot.ui.components.OverlayButton
import com.akfaiz.cabpilot.ui.components.OverlayShape
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.distanceWords

/** The longest search the PC takes. */
private const val MAX_QUERY = 64

/**
 * Where to drive, apart from the job: the nearest fuel, rest area or repair service, or a city or company found by
 * name. [canAsk] is false while the PC cannot answer; the panel then says so. One list, so a short screen with the
 * keyboard up can still scroll to everything.
 */
@Composable
fun NavigationPanel(
    search: PlaceSearchState,
    canAsk: Boolean,
    onSearch: (query: String) -> Unit,
    onPick: (FoundPlace) -> Unit,
    onFindStop: (StopKind) -> Unit,
    onDismiss: () -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        // The dialog's own focus, not the map's: letting it go puts the keyboard away, so the results show.
        val focus = LocalFocusManager.current
        val submit = {
            if (canAsk) {
                focus.clearFocus()
                onSearch(query)
            }
        }
        Surface(shape = OverlayShape, modifier = Modifier.padding(16.dp).widthIn(max = 560.dp).fillMaxWidth()) {
            LazyColumn(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.nav_panel_title), style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                        OverlayButton(stringResource(R.string.nav_panel_close), onDismiss, elevated = false) { tint -> CloseGlyph(tint) }
                    }
                }
                if (!canAsk) {
                    item { Text(stringResource(R.string.nav_panel_unavailable), color = MaterialTheme.colorScheme.onSurfaceVariant) }
                }
                item {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.nav_nearest), style = MaterialTheme.typography.titleSmall)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            for (kind in StopKind.entries) {
                                val words = stringResource(
                                    when (kind) {
                                        StopKind.FUEL -> R.string.nav_nearest_fuel
                                        StopKind.REST -> R.string.nav_nearest_rest
                                        StopKind.REPAIR -> R.string.nav_nearest_repair
                                    },
                                )
                                FilledTonalButton(
                                    onClick = { onFindStop(kind) },
                                    enabled = canAsk,
                                    shape = OverlayShape,
                                    modifier = Modifier.weight(1f).heightIn(min = 56.dp),
                                ) { Text(words, maxLines = 2) }
                            }
                        }
                    }
                }
                item {
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it.take(MAX_QUERY) },
                        enabled = canAsk,
                        singleLine = true,
                        label = { Text(stringResource(R.string.nav_search_field)) },
                        trailingIcon = {
                            IconButton(onClick = submit, enabled = canAsk) {
                                Icon(painterResource(R.drawable.ic_search), contentDescription = stringResource(R.string.nav_search_action))
                            }
                        },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { submit() }),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (search.searching) {
                    item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
                }
                search.problem?.let { problem -> item { Problem(problem) } }
                if (search.places?.isEmpty() == true) {
                    item { Text(stringResource(R.string.nav_search_nothing), color = MaterialTheme.colorScheme.onSurfaceVariant) }
                }
                items(search.places.orEmpty()) { place -> PlaceRow(place, enabled = canAsk) { onPick(place) } }
            }
        }
    }
}

/** One result: what it is called, then its city and how far off it is. */
@Composable
private fun PlaceRow(place: FoundPlace, enabled: Boolean, onClick: () -> Unit) {
    val far = place.distanceM?.let { stringResource(R.string.nav_straight_distance, distanceWords(it)) }
    val city = place.city
    val below = if (city != null && far != null) stringResource(R.string.nav_summary, city, far) else city ?: far
    Column(
        Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = onClick).heightIn(min = 56.dp).padding(vertical = 8.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(place.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (below != null) {
            Text(below, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
