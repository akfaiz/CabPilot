package com.akfaiz.cabpilot.ui.maps

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.MapStanding
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.mapsByGame
import com.akfaiz.cabpilot.maps.MapsUiState
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.BusyRing
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.PageButton
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.ProgressBar
import com.akfaiz.cabpilot.ui.components.Question
import com.akfaiz.cabpilot.ui.components.RefreshGlyph
import com.akfaiz.cabpilot.ui.components.ScreenHeader
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.settingsWords
import com.akfaiz.cabpilot.ui.components.StatusDot
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.pageEnd
import com.akfaiz.cabpilot.ui.statusLabel
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlinx.coroutines.delay

/**
 * The map library, and Home while no map is open: the line under the title says which PC and how the link is. With no
 * map saved either it is the last step of setting up, and says so.
 * "On this tablet" lists the maps already downloaded, which open without the PC; "On your PC" lists
 * the maps the PC offers that are not here yet and downloads one on request. Each list keeps the maps of the two games
 * apart. Downloads are explicit, and leaving cancels a transfer.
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
    /** Download the newer build the PC has of a map, in the place of it. */
    onUpdate: (LocalMap) -> Unit,
    onCancelDownload: () -> Unit,
    onCloseMap: () -> Unit,
    /** Null while the library is Home: there is nowhere to go back to. */
    onBack: (() -> Unit)?,
    onBackToMap: () -> Unit,
    onSettings: (() -> Unit)?,
    /** Set when the pairing no longer works: the PC is not asked, and this leads to pairing anew. */
    onPairAgain: (() -> Unit)?,
    /** Set while Android does not let the app reach the PC, which is not asked then either: this asks for the permission. */
    onAllowNetwork: (() -> Unit)?,
    /** Android does not ask any more: [onAllowNetwork] opens its settings. */
    onlyInSettings: Boolean,
) {
    val canAskPc = onPairAgain == null && onAllowNetwork == null
    // Ask the PC when the library is first shown; leaving cancels a transfer that is still running.
    LaunchedEffect(paired, canAskPc) { if (canAskPc) onRefresh() }
    // A PC that could not be reached is asked again once the live link is up.
    val connected = live.link == LinkState.CONNECTED
    LaunchedEffect(connected) { if (connected && canAskPc && state.listFailed) onRefresh() }
    DisposableEffect(Unit) { onDispose { onCancelDownload() } }
    var deleting by remember { mutableStateOf<LocalMap?>(null) }
    val settingUp = onBack == null && state.saved.isEmpty()

    Page(toEdge = true) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ScreenHeader(stringResource(if (settingUp) R.string.maps_setup_title else R.string.maps_title), onBack) {
                if (canAskPc) {
                    PageButton(stringResource(R.string.maps_refresh), onRefresh, enabled = state.downloading == null) { RefreshGlyph(it) }
                } else if (onPairAgain != null) {
                    ActionButton(stringResource(R.string.repair_pair_again), onPairAgain)
                }
                // Leaving the library stops a transfer, so Settings waits until it is done or cancelled.
                if (onSettings != null) {
                    PageButton(settingsWords(), onSettings, enabled = state.downloading == null) { SettingsGlyph(it, 24.dp) }
                }
            }
            val (status, statusColor) = statusLabel(live)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                StatusDot(statusColor, pulsing = live.isTrying)
                Text(stringResource(R.string.maps_link_line, paired.displayName, status), style = CabType.note)
            }
            Problem(state.problem ?: state.updateProblem)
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
                    Column {
                        InfoCard {
                            Text(stringResource(R.string.maps_downloading, (state.progress * 100).toInt()), style = CabType.title)
                            ProgressBar({ progress }, Modifier.padding(vertical = 10.dp))
                            ActionButton(stringResource(R.string.maps_cancel_download), onCancelDownload, kind = ActionKind.QUIET)
                        }
                    }
                } else {
                    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = pageEnd()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (settingUp) Note(stringResource(R.string.maps_setup_note)) else SectionTitle(stringResource(R.string.maps_saved_heading))
                        if (state.saved.isEmpty() && !settingUp) Note(stringResource(R.string.maps_saved_empty))
                        val saved = mapsByGame(state.saved) { it.manifest.game }
                        // A map already saved here is not offered again: it is listed under "On this device", with Open.
                        // Nor is the newer build of one, which is the update of that map.
                        val updates = state.standings.values.mapNotNull { (it as? MapStanding.Newer)?.map?.sha256 }
                        val toDownload = state.available?.filter { offered -> offered.sha256 !in updates && state.saved.none { it.manifest.sha256 == offered.sha256 } }
                        val offered = if (canAskPc) mapsByGame(toDownload.orEmpty()) { it.game } else emptyList()
                        // The games are named only when there are maps of more than one: each card says its own anyway.
                        val nameGames = (saved + offered).distinctBy { it.game }.size > 1
                        saved.forEach { group ->
                            if (nameGames) GameTitle(group.game)
                            group.maps.forEach { item ->
                                val manifest = item.manifest
                                MapCard(
                                    title = stringResource(R.string.map_title_line, manifest.game.uppercase(), regionName(manifest.module)),
                                    sizeBytes = manifest.packageSize,
                                    profile = manifest.profile,
                                    sourceMapId = manifest.sourceMapId,
                                    live = live,
                                    standing = state.standings[manifest.sha256],
                                ) {
                                    val newer = canAskPc && state.standings[manifest.sha256] is MapStanding.Newer
                                    if (newer) ActionButton(stringResource(R.string.maps_update), { onUpdate(item) }, enabled = state.opening == null)
                                    // One button stands out.
                                    val kind = if (newer) ActionKind.QUIET else ActionKind.PRIMARY
                                    // The map already shown is returned to, not opened again.
                                    if (state.opened?.manifest?.sha256 == manifest.sha256) {
                                        ActionButton(stringResource(R.string.maps_back_to_map), onBackToMap, kind = kind)
                                        ActionButton(stringResource(R.string.maps_close_map), onCloseMap, kind = ActionKind.QUIET)
                                    } else {
                                        ActionButton(
                                            stringResource(if (state.opening == item) R.string.maps_opening else R.string.maps_open),
                                            onClick = { onOpen(item) },
                                            kind = kind,
                                            enabled = state.opening == null,
                                        )
                                    }
                                    ActionButton(stringResource(R.string.maps_delete), { deleting = item }, kind = ActionKind.QUIET, enabled = state.opening == null)
                                }
                            }
                        }
                        // With nothing on the PC but updates of what is here, the cards above say it all.
                        if (onPairAgain == null && !(canAskPc && updates.isNotEmpty() && toDownload.isNullOrEmpty())) {
                            SectionTitle(stringResource(R.string.maps_available_heading))
                            val available = state.available
                            when {
                                onAllowNetwork != null -> {
                                    Note(stringResource(if (onlyInSettings) R.string.maps_need_permission_settings else R.string.maps_need_permission))
                                    ActionButton(
                                        stringResource(if (onlyInSettings) R.string.permission_open_settings else R.string.maps_allow),
                                        onAllowNetwork,
                                    )
                                }
                                available == null && state.listFailed -> Note(stringResource(R.string.maps_pc_unreachable))
                                available == null && state.problem == null -> Note(stringResource(R.string.maps_loading))
                                available == null -> Unit
                                available.isEmpty() -> Note(stringResource(R.string.maps_none_published))
                                toDownload.isNullOrEmpty() -> Note(stringResource(R.string.maps_all_saved))
                                else -> offered.forEach { group ->
                                    if (nameGames) GameTitle(group.game)
                                    group.maps.forEach { item ->
                                        MapCard(
                                            title = stringResource(
                                                R.string.map_title_line,
                                                (item.game ?: stringResource(R.string.map_default_name)).uppercase(),
                                                item.module?.let { regionName(it) } ?: stringResource(R.string.map_unknown_region),
                                            ),
                                            sizeBytes = item.packageSize,
                                            profile = item.profile,
                                            sourceMapId = item.sourceMapId,
                                            live = live,
                                        ) {
                                            ActionButton(stringResource(R.string.maps_download), { onDownload(item) }, enabled = state.opening == null)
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
        Question(
            title = stringResource(R.string.maps_delete_title),
            body = stringResource(R.string.maps_delete_body),
            confirm = stringResource(R.string.maps_delete),
            onConfirm = { deleting = null; onDelete(map) },
            onDismiss = { deleting = null },
        )
    }
}

/** How long the screen stays empty before it says that the map is being opened: most maps open sooner. */
private const val OPENING_WORDS_MS = 400L

/** While the map last looked at is checked and opened, at the start of the app. */
@Composable
fun OpeningScreen() {
    var slow by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(OPENING_WORDS_MS)
        slow = true
    }
    Page {
        if (slow) {
            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally)) {
                BusyRing()
                Text(stringResource(R.string.maps_opening))
            }
        }
    }
}

@Composable
private fun Note(text: String) {
    Text(text, color = Cab.colors.inkQuiet)
}

/** The game whose maps follow, within a section of the list. */
@Composable
private fun GameTitle(game: GameKind) {
    val name = when (game) {
        GameKind.ETS2 -> R.string.maps_game_ets2
        GameKind.ATS -> R.string.maps_game_ats
        GameKind.UNKNOWN -> R.string.maps_game_other
    }
    Text(stringResource(name), style = CabType.heading, modifier = Modifier.padding(top = 8.dp).semantics { heading() })
}

/** The part of the world a game's map module is, by name. A module of a mod's own goes by what the mod calls it. */
@Composable
private fun regionName(module: String): String = when (module) {
    "europe" -> stringResource(R.string.region_europe)
    "usa" -> stringResource(R.string.region_usa)
    else -> module
}

/** One map: what it is, whose profile it is for, whether it fits the game that is running, and what to do with it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MapCard(
    title: String,
    sizeBytes: Long,
    profile: ProfileRef,
    sourceMapId: String,
    live: LiveState,
    /** What is to be said against it. */
    standing: MapStanding? = null,
    actions: @Composable () -> Unit,
) {
    val fit = sourceFit(sourceMapId, live)
    InfoCard {
        Text(title, style = CabType.title)
        Text(profileLine(profile, live), style = CabType.note)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            StatusDot(fit.color())
            Text(stringResource(fit.words), style = CabType.note, color = Cab.colors.inkQuiet)
        }
        if (standing != null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            StatusDot(StatusColors.stale)
            Text(stringResource(if (standing is MapStanding.Newer) R.string.maps_newer else R.string.maps_outdated), style = CabType.note)
        }
        Text(stringResource(R.string.map_size_line, "%.1f".format(sizeBytes / 1_000_000.0)), style = CabType.note, color = Cab.colors.inkQuiet)
        FlowRow(
            Modifier.padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) { actions() }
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
