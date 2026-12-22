package com.akfaiz.cabpilot.ui.maps

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.maps.MapsUiState
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.StatusDot
import com.akfaiz.cabpilot.ui.components.ScreenHeader
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.ui.theme.StatusColors

/**
 * The map library, and Home while no map is open: the line under the title says which PC and how the link is.
 * "On this tablet" lists the maps already downloaded, which open without the PC; "On your PC" lists
 * the maps the PC offers that are not here yet and downloads one on request. Downloads are explicit, and
 * leaving cancels a transfer.
 */
@Composable
fun MapsScreen(
    paired: PairedInfo,
    live: LiveState,
    state: MapsUiState,
    onRefresh: () -> Unit,
    onOpen: (LocalMap) -> Unit,
    onDelete: (LocalMap) -> Unit,
    onDownload: (AvailableMap) -> Unit,
    onCancelDownload: () -> Unit,
    onCloseMap: () -> Unit,
    onBack: (() -> Unit)?,
    onSettings: (() -> Unit)?,
    /** Set when the pairing no longer works: the PC is not asked, and this leads to pairing anew. */
    onPairAgain: (() -> Unit)?,
) {
    // Ask the PC when the library is first shown; leaving cancels a transfer that is still running.
    LaunchedEffect(paired) { if (onPairAgain == null) onRefresh() }
    // A PC that could not be reached is asked again once the live link is up.
    val connected = live.link == LinkState.CONNECTED
    LaunchedEffect(connected) { if (connected && state.listFailed) onRefresh() }
    DisposableEffect(Unit) { onDispose { onCancelDownload() } }
    var deleting by remember { mutableStateOf<LocalMap?>(null) }

    Page {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ScreenHeader(stringResource(R.string.maps_title), onBack) {
                if (state.opened != null) TextButton(onClick = onCloseMap) { Text(stringResource(R.string.maps_close_map)) }
                if (onPairAgain == null) {
                    TextButton(onClick = onRefresh, enabled = state.downloading == null) { Text(stringResource(R.string.maps_refresh)) }
                } else {
                    TextButton(onClick = onPairAgain) { Text(stringResource(R.string.repair_pair_again)) }
                }
                // Leaving the library stops a transfer, so Settings waits until it is done or cancelled.
                if (onSettings != null) {
                    TextButton(onClick = onSettings, enabled = state.downloading == null) { Text(stringResource(R.string.settings_title)) }
                }
            }
            val (status, statusColor) = statusLabel(live)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                StatusDot(statusColor, pulsing = live.link == LinkState.CONNECTING || live.link == LinkState.WAITING_TO_RETRY)
                Text(stringResource(R.string.maps_link_line, paired.displayName, status), style = MaterialTheme.typography.bodyMedium)
            }
            Problem(state.problem)
            val downloading = state.downloading
            val progress by animateFloatAsState(state.progress, tween(250), label = "downloadProgress")
            // The list and the download panel trade places with a fade, not a cut.
            AnimatedContent(
                targetState = downloading != null,
                modifier = Modifier.weight(1f),
                transitionSpec = { fadeIn(tween(220, delayMillis = 60)) togetherWith fadeOut(tween(120)) },
                label = "mapsPanel",
            ) { isDownloading ->
                if (isDownloading) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.maps_downloading, (state.progress * 100).toInt()), style = MaterialTheme.typography.titleMedium)
                        LinearProgressIndicator(progress = { progress }, modifier = Modifier.fillMaxWidth())
                        OutlinedButton(onClick = onCancelDownload) { Text(stringResource(R.string.maps_cancel_download)) }
                    }
                } else {
                    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Heading(R.string.maps_saved_heading)
                        if (state.saved.isEmpty()) Note(stringResource(R.string.maps_saved_empty))
                        state.saved.forEach { item ->
                            val manifest = item.manifest
                            MapCard(
                                title = stringResource(R.string.map_title_line, manifest.game.uppercase(), manifest.module),
                                sizeBytes = manifest.packageSize,
                                profile = manifest.profile,
                                sourceMapId = manifest.sourceMapId,
                                live = live,
                            ) {
                                // The map already shown is returned to, not opened again.
                                if (onBack != null && state.opened?.manifest?.sha256 == manifest.sha256) {
                                    Button(onClick = onBack) { Text(stringResource(R.string.maps_back_to_map)) }
                                } else {
                                    Button(onClick = { onOpen(item) }, enabled = state.opening == null) {
                                        Text(stringResource(if (state.opening == item) R.string.maps_opening else R.string.maps_open))
                                    }
                                }
                                TextButton(onClick = { deleting = item }, enabled = state.opening == null) {
                                    Text(stringResource(R.string.maps_delete))
                                }
                            }
                        }
                        if (onPairAgain == null) {
                            Heading(R.string.maps_available_heading)
                            val available = state.available
                            // A map already saved here is not offered again: it is listed above, with Open.
                            val toDownload = available?.filter { offered -> state.saved.none { it.manifest.sha256 == offered.sha256 } }
                            when {
                                available == null && state.listFailed -> Note(stringResource(R.string.maps_pc_unreachable))
                                available == null && state.problem == null -> Note(stringResource(R.string.maps_loading))
                                available == null -> Unit
                                available.isEmpty() -> Note(stringResource(R.string.maps_none_published))
                                toDownload.isNullOrEmpty() -> Note(stringResource(R.string.maps_all_saved))
                                else -> toDownload.forEach { item ->
                                    MapCard(
                                        title = stringResource(
                                            R.string.map_title_line,
                                            (item.game ?: stringResource(R.string.map_default_name)).uppercase(),
                                            item.module ?: stringResource(R.string.map_unknown_region),
                                        ),
                                        sizeBytes = item.packageSize,
                                        profile = item.profile,
                                        sourceMapId = item.sourceMapId,
                                        live = live,
                                    ) {
                                        Button(onClick = { onDownload(item) }, enabled = state.opening == null) {
                                            Text(stringResource(R.string.maps_download))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    deleting?.let { map ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text(stringResource(R.string.maps_delete_title)) },
            text = { Text(stringResource(R.string.maps_delete_body)) },
            confirmButton = {
                TextButton(onClick = { deleting = null; onDelete(map) }) { Text(stringResource(R.string.maps_delete)) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}

@Composable
private fun Heading(id: Int) {
    Text(
        stringResource(id),
        style = MaterialTheme.typography.titleSmall,
        fontWeight = FontWeight.SemiBold,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(top = 8.dp),
    )
}

@Composable
private fun Note(text: String) {
    Text(text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** One map: what it is, whose profile it is for, whether it fits the game that is running, and what to do with it. */
@Composable
private fun MapCard(
    title: String,
    sizeBytes: Long,
    profile: ProfileRef,
    sourceMapId: String,
    live: LiveState,
    actions: @Composable () -> Unit,
) {
    val fit = sourceFit(sourceMapId, live)
    InfoCard {
        Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Text(profileLine(profile, live), style = MaterialTheme.typography.bodyMedium)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            StatusDot(fit.color())
            Text(stringResource(fit.words), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text(
            stringResource(R.string.map_size_line, "%.1f".format(sizeBytes / 1_000_000.0)),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { actions() }
    }
}

/** The last snapshot, but only from a PC that is connected with fresh data: one that went away says nothing about the active map. */
private fun currentSnapshot(live: LiveState) =
    live.snapshot?.takeIf { live.isFresh }

/** The profile a map was built for, and whether that is the one in the game now. */
@Composable
private fun profileLine(profile: ProfileRef, live: LiveState): String {
    val playing = currentSnapshot(live)?.profile?.id == profile.id
    return stringResource(if (playing) R.string.map_profile_playing else R.string.map_profile_line, profile.name)
}

/** Whether a map fits the game that is running, by its source identity: the words and the dot's color. */
private enum class Fit(val words: Int) {
    UNKNOWN(R.string.map_source_unknown),
    MATCHES(R.string.map_source_matches),
    DIFFERS(R.string.map_source_differs),
}

@Composable
private fun Fit.color() = when (this) {
    Fit.UNKNOWN -> StatusColors.offline
    Fit.MATCHES -> StatusColors.live
    Fit.DIFFERS -> StatusColors.stale
}

private fun sourceFit(sourceMapId: String, live: LiveState): Fit {
    val current = currentSnapshot(live)?.sourceMapId
    return when {
        current == null -> Fit.UNKNOWN
        sourceMapId == current -> Fit.MATCHES
        else -> Fit.DIFFERS
    }
}
