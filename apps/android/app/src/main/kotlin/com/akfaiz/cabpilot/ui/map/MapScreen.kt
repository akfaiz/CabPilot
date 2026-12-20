package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.akfaiz.cabpilot.core.domain.guidance.GuidanceSession
import com.akfaiz.cabpilot.ui.components.VoiceGlyph
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.presentation.destinationAt
import com.akfaiz.cabpilot.core.presentation.routeOnMap
import com.akfaiz.cabpilot.core.presentation.noticeFor
import com.akfaiz.cabpilot.ui.components.MapsGlyph
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.OrientationGlyph
import com.akfaiz.cabpilot.ui.components.OverlayButton
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.RecenterGlyph
import com.akfaiz.cabpilot.ui.components.RouteCard
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.SpeedCard
import com.akfaiz.cabpilot.ui.components.StatusChip
import com.akfaiz.cabpilot.ui.statusLabel

/**
 * The map, full screen, with the controls floating over it as in a navigation app: the state at the top, the
 * buttons at the side, speed at the bottom. The marker obeys the same identity and freshness rules as ever
 * (`VectorManifest.liveMarker`); the banner under the state says why a truck is hidden.
 */
@Composable
fun MapScreen(
    pkg: VectorPackage,
    live: LiveState,
    headingUpByDefault: Boolean,
    onMaps: () -> Unit,
    onSettings: () -> Unit,
    onSetDestination: (x: Double, z: Double) -> Unit,
    onClearDestination: () -> Unit,
) {
    val manifest = pkg.manifest
    var following by rememberSaveable { mutableStateOf(true) }
    var headingUp by rememberSaveable(headingUpByDefault) { mutableStateOf(headingUpByDefault) }
    var problem by remember { mutableStateOf<UiText?>(null) }

    val fresh = live.isFresh
    val marker = manifest.liveMarker(live.snapshot, fresh)
    val notice = manifest.noticeFor(live.snapshot, fresh, marker)
    val (statusWords, statusColor) = statusLabel(live)
    val route = manifest.routeOnMap(live.snapshot, live.route, fresh)

    // Turn by turn: the turns of the route the PC sent. Only on the map the game runs.
    val guidance = remember { GuidanceSession() }
    LaunchedEffect(guidance, route != null, live.route?.revision) { guidance.setRoute(if (route != null) live.route else null) }
    val snapshot = live.snapshot
    LaunchedEffect(guidance, snapshot?.sequence, fresh) {
        if (fresh && route != null && snapshot != null) guidance.onSnapshot(snapshot)
    }
    val turn by guidance.state.collectAsStateWithLifecycle()
    var voiceOn by rememberSaveable { mutableStateOf(false) }
    Voice(turn?.spoken, voiceOn)
    // A route that cannot be drawn says why, when the game does run this map.
    val routeNotice = if (manifest.matchesMap(live.snapshot)) live.route?.status else null

    val speed = live.snapshot?.vehicle?.speedMps?.let { Display.speedKmh(it).toString() } ?: "–"
    val gear = Display.gearLabel(live.snapshot?.vehicle?.gear)
    val heading = live.snapshot?.position?.headingRad?.let { Display.compassBearingDegrees(it) }
        ?.let { "${Display.compassPoint(it)} ${"%03d".format(it.toInt())}°" } ?: "–"

    Box(Modifier.fillMaxSize()) {
        VectorMapView(
            pkg = pkg,
            marker = marker,
            following = following,
            onFollowingChange = { following = it },
            headingUp = headingUp,
            onProblem = { problem = it },
            modifier = Modifier.fillMaxSize(),
            route = route,
            onLongPress = { lon, lat ->
                // Only on the map the game runs, and only while the PC is there to answer.
                if (live.link == LinkState.CONNECTED) {
                    manifest.destinationAt(live.snapshot, lon, lat)?.let { onSetDestination(it.x, it.z) }
                }
            },
        )

        Column(
            Modifier.align(Alignment.TopStart).safeDrawingPadding().padding(16.dp).padding(end = 80.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            StatusChip(
                words = statusWords,
                color = statusColor,
                detail = listOfNotNull(manifest.game.uppercase(), manifest.module).joinToString(" · "),
            )
            noticeWords(notice)?.let { NoticeBanner(it) }
            when (routeNotice) {
                RouteStatus.NO_ROUTE -> NoticeBanner(stringResource(R.string.nav_no_route))
                RouteStatus.NO_ROUTE_DATA -> NoticeBanner(stringResource(R.string.nav_no_route_data))
                else -> Unit
            }
            Problem(problem)
            Problem(live.routeProblem)
        }

        Column(
            Modifier.align(Alignment.TopEnd).safeDrawingPadding().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.End,
        ) {
            OverlayButton(stringResource(R.string.map_action_maps), onMaps) { tint -> MapsGlyph(tint) }
            OverlayButton(stringResource(R.string.map_action_settings), onSettings) { tint -> SettingsGlyph(tint) }
            if (route != null) {
                OverlayButton(
                    description = stringResource(if (voiceOn) R.string.nav_voice_off else R.string.nav_voice_on),
                    onClick = { voiceOn = !voiceOn },
                    emphasized = voiceOn,
                ) { tint -> VoiceGlyph(voiceOn, tint) }
            }
        }

        Column(
            Modifier.align(Alignment.BottomEnd).safeDrawingPadding().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.End,
        ) {
            if (!following && marker != null) {
                OverlayButton(stringResource(R.string.map_action_recenter), { following = true }, emphasized = true) { tint -> RecenterGlyph(tint) }
            }
            OverlayButton(
                description = stringResource(if (headingUp) R.string.map_action_north_up else R.string.map_action_heading_up),
                onClick = {
                    headingUp = !headingUp
                    if (marker != null) following = true
                },
            ) { tint -> OrientationGlyph(headingUp, tint) }
        }

        if (route != null) {
            RouteCard(
                route = route,
                turn = turn,
                onClear = onClearDestination,
                modifier = Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(16.dp)
                    .padding(start = 200.dp, end = 80.dp),
            )
        }

        SpeedCard(
            speed = speed,
            speedUnit = stringResource(R.string.unit_kmh),
            gear = gear,
            gearUnit = stringResource(R.string.unit_gear),
            heading = heading,
            headingUnit = stringResource(R.string.unit_heading),
            fresh = fresh,
            description = stringResource(R.string.map_speed_description, speed),
            modifier = Modifier.align(Alignment.BottomStart).safeDrawingPadding().padding(16.dp),
        )
    }
}

@Composable
private fun noticeWords(notice: MapNotice): String? = when (notice) {
    MapNotice.NONE -> null
    MapNotice.UNKNOWN_MAP -> stringResource(R.string.map_notice_unknown)
    MapNotice.UNKNOWN_MAP_WHILE_DRIVING -> stringResource(R.string.map_notice_unknown_game)
    MapNotice.MISMATCH -> stringResource(R.string.map_notice_mismatch)
    MapNotice.WAITING -> stringResource(R.string.map_notice_waiting)
    MapNotice.OUTSIDE -> stringResource(R.string.map_notice_outside)
}
