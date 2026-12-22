package com.akfaiz.cabpilot.ui.onboarding

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.connection.AppUiState
import com.akfaiz.cabpilot.connection.PairingOffer
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.theme.Brand
import com.akfaiz.cabpilot.ui.theme.StatusColors

@Composable
fun OnboardingScreen(
    state: AppUiState,
    onScan: () -> Unit,
    onPaste: (link: String, host: String?) -> Unit,
    onSettings: () -> Unit,
) {
    var link by rememberSaveable { mutableStateOf("") }
    var host by rememberSaveable { mutableStateOf("") }
    // Scanning is the way in; typing the link is for a device with no camera, so it stays out of sight until asked for.
    var typing by rememberSaveable { mutableStateOf(false) }
    Page {
        Column(
            Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            TopRow(onSettings)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.onboarding_title), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
                Text(
                    stringResource(R.string.onboarding_body),
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            InfoCard {
                Step(1, R.string.onboarding_step_1)
                Step(2, R.string.onboarding_step_2)
                Step(3, R.string.onboarding_step_3)
                Text(
                    stringResource(R.string.onboarding_same_wifi),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 6.dp),
                )
            }
            Button(onClick = onScan, enabled = !state.busy, modifier = Modifier.fillMaxWidth().height(56.dp)) {
                Text(stringResource(R.string.onboarding_scan))
            }
            // One block, so the animated parts that are empty at rest do not each add a gap between the spaced children.
            Column {
                Problem(state.problem)
                Busy(state.busy, R.string.onboarding_reaching)
                TextButton(onClick = { typing = !typing }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Text(stringResource(R.string.onboarding_paste_heading))
                }
                AnimatedVisibility(visible = typing, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                    Column(Modifier.padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        OutlinedTextField(
                            value = link,
                            onValueChange = { link = it },
                            label = { Text(stringResource(R.string.onboarding_link_label)) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = host,
                            onValueChange = { host = it },
                            label = { Text(stringResource(R.string.onboarding_address_label)) },
                            supportingText = { Text(stringResource(R.string.onboarding_address_hint)) },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Button(
                            onClick = { onPaste(link, host.ifBlank { null }) },
                            enabled = link.isNotBlank() && !state.busy,
                            modifier = Modifier.fillMaxWidth().height(48.dp),
                        ) { Text(stringResource(R.string.action_continue)) }
                    }
                }
            }
        }
    }
}

/** The app's name, and the way to Settings before there is a map to reach it from: the language can be changed first. */
@Composable
private fun TopRow(onSettings: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.app_name),
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = onSettings, modifier = Modifier.heightIn(min = 48.dp)) {
            SettingsGlyph(MaterialTheme.colorScheme.primary)
            Text(stringResource(R.string.settings_title), modifier = Modifier.padding(start = 8.dp))
        }
    }
}

/** The pairing no longer works: the PC removed this device, or its identity changed. Only pairing again helps. */
@Composable
fun RepairScreen(pcName: String, reason: String, onPairAgain: () -> Unit, onOpenMaps: (() -> Unit)?) {
    Page {
        Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(pcName, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
            Text(reason, style = MaterialTheme.typography.bodyLarge, color = StatusColors.problem)
            Button(onClick = onPairAgain, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.repair_pair_again)) }
            if (onOpenMaps != null) {
                OutlinedButton(onClick = onOpenMaps, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.repair_open_maps)) }
            }
        }
    }
}

/** A spinner and what is happening, easing in while the app waits on the PC. */
@Composable
private fun Busy(busy: Boolean, words: Int) {
    AnimatedVisibility(visible = busy, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator(Modifier.padding(4.dp))
            Text(stringResource(words))
        }
    }
}

/** One numbered line of the pairing instructions. */
@Composable
private fun Step(number: Int, text: Int) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
        Box(
            Modifier.size(24.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                number.toString(),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onPrimaryContainer,
            )
        }
        Text(stringResource(text), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
    }
}

@Composable
fun ScanScreen(onCode: (String) -> Unit, onCancel: () -> Unit) {
    // Over the camera picture the panels are dark in either theme, so white words always read.
    val panel = Brand.CabNavy.copy(alpha = 0.8f)
    Box(Modifier.fillMaxSize()) {
        QrScanner(onCode = onCode, modifier = Modifier.fillMaxSize())
        Column(
            Modifier.fillMaxSize().safeDrawingPadding().padding(24.dp),
            verticalArrangement = Arrangement.SpaceBetween,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Surface(color = panel, shape = MaterialTheme.shapes.medium) {
                Text(stringResource(R.string.scan_hint), modifier = Modifier.padding(16.dp), color = Color.White)
            }
            OutlinedButton(onClick = onCancel, colors = ButtonDefaults.outlinedButtonColors(containerColor = panel, contentColor = Color.White)) {
                Text(stringResource(R.string.action_cancel))
            }
        }
    }
}

@Composable
fun ConfirmScreen(offer: PairingOffer, state: AppUiState, onConfirm: () -> Unit, onCancel: () -> Unit) {
    Page {
        Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.confirm_title, offer.serverName), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
            Text(
                stringResource(R.string.confirm_body),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                stringResource(R.string.confirm_address, offer.link.host, offer.link.port),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Column {
                Problem(state.problem)
                Busy(state.busy, R.string.confirm_waiting)
            }
            Button(onClick = onConfirm, enabled = !state.busy, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.confirm_pair)) }
            OutlinedButton(onClick = onCancel, enabled = !state.busy, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.action_cancel)) }
        }
    }
}

@Composable
fun PermissionScreen(state: AppUiState, onRequest: () -> Unit, onSettings: () -> Unit) {
    Page {
        Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            TopRow(onSettings)
            Text(stringResource(R.string.permission_title), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
            Text(
                stringResource(R.string.permission_body),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Problem(state.problem)
            Button(onClick = onRequest, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.action_continue)) }
        }
    }
}
