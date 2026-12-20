package com.akfaiz.cabpilot.ui.dashboard

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.connection.AppUiState
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.statusLabel

/** The live readouts, the home screen until a map is opened. */
@Composable
fun DashboardScreen(paired: PairedInfo, state: AppUiState, onMaps: () -> Unit, onSettings: () -> Unit, onForget: () -> Unit) {
    val live = state.live
    // After "removed" or "identity changed" nothing from before may look current, so show dashes.
    val terminal = live.link == LinkState.NEEDS_REPAIR || live.link == LinkState.IDENTITY_CHANGED
    val snapshot = if (terminal) null else live.snapshot
    val fresh = live.freshness == Freshness.LIVE && !terminal
    val (label, color) = statusLabel(live)

    Page {
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f)) {
                    Text(paired.displayName, style = MaterialTheme.typography.titleMedium)
                    Text(label, color = color, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                }
                if (terminal) {
                    Button(onClick = onForget) { Text(stringResource(R.string.dashboard_pair_again)) }
                } else {
                    TextButton(onClick = onSettings) { Text(stringResource(R.string.dashboard_settings)) }
                }
            }
            val speed = snapshot?.vehicle?.speedMps?.let { Display.speedKmh(it).toString() } ?: "–"
            val gear = Display.gearLabel(snapshot?.vehicle?.gear)
            val rpm = snapshot?.vehicle?.engineRpm?.let { "%,d".format(it.toInt()) } ?: "–"
            val heading = snapshot?.position?.headingRad?.let { Display.compassBearingDegrees(it) }
                ?.let { "${Display.compassPoint(it)} ${"%03d".format(it.toInt())}°" } ?: "–"
            val kmh = stringResource(R.string.unit_kmh)
            val gearUnit = stringResource(R.string.unit_gear)
            val rpmUnit = stringResource(R.string.unit_rpm)
            val headingUnit = stringResource(R.string.unit_heading)
            // Old values stay visible but dimmed, so a frozen number never looks current.
            BoxWithConstraints(Modifier.fillMaxWidth().weight(1f).alpha(if (fresh) 1f else 0.45f)) {
                if (maxWidth > maxHeight) {
                    Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                        Readout(speed, kmh, big = true, modifier = Modifier.weight(2f))
                        Readout(gear, gearUnit, modifier = Modifier.weight(1f))
                        Readout(rpm, rpmUnit, modifier = Modifier.weight(1.4f))
                        Readout(heading, headingUnit, modifier = Modifier.weight(1.4f))
                    }
                } else {
                    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center) {
                        Readout(speed, kmh, big = true, modifier = Modifier.fillMaxWidth())
                        Spacer(Modifier.height(32.dp))
                        Row(Modifier.fillMaxWidth()) {
                            Readout(gear, gearUnit, modifier = Modifier.weight(1f))
                            Readout(rpm, rpmUnit, modifier = Modifier.weight(1.3f))
                            Readout(heading, headingUnit, modifier = Modifier.weight(1.4f))
                        }
                    }
                }
            }
            if (!terminal) {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(stringResource(R.string.dashboard_no_map_title), style = MaterialTheme.typography.titleSmall)
                    Text(
                        stringResource(R.string.dashboard_no_map_body),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Button(onClick = onMaps, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.dashboard_open_maps)) }
            }
        }
    }
}

@Composable
private fun Readout(value: String, unit: String, modifier: Modifier = Modifier, big: Boolean = false) {
    val description = stringResource(R.string.readout_description, value, unit)
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = modifier.semantics(mergeDescendants = true) { contentDescription = description },
    ) {
        Text(
            value,
            fontSize = if (big) 96.sp else 32.sp,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
            maxLines = 1,
            softWrap = false,
        )
        Text(unit, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
