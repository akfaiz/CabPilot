package com.akfaiz.cabpilot.ui.onboarding

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.connection.AppUiState
import com.akfaiz.cabpilot.connection.PairingOffer
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.BusyRing
import com.akfaiz.cabpilot.ui.components.Field
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.PageButton
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.SettingsGlyph
import com.akfaiz.cabpilot.ui.components.settingsWords
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Brand
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import kotlinx.coroutines.flow.collectLatest

@Composable
fun OnboardingScreen(
    state: AppUiState,
    onScan: () -> Unit,
    onPaste: (link: String, host: String?) -> Unit,
    onSettings: () -> Unit,
) {
    val link = rememberTextFieldState()
    val host = rememberTextFieldState()
    // Scanning is the way in; typing the link is for a device with no camera, so it stays out of sight until asked for.
    var typing by rememberSaveable { mutableStateOf(false) }
    CenteredPage(gap = 16.dp, top = { TopRow(onSettings) }) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.onboarding_title), style = CabType.screen)
            Text(
                stringResource(R.string.onboarding_body),
                color = Cab.colors.inkQuiet,
            )
        }
        InfoCard {
            Step(1, R.string.onboarding_step_1)
            Step(2, R.string.onboarding_step_2)
            Step(3, R.string.onboarding_step_3)
            Text(
                stringResource(R.string.onboarding_same_wifi),
                style = CabType.note,
                color = Cab.colors.inkQuiet,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        ActionButton(stringResource(R.string.onboarding_scan), onScan, Modifier.fillMaxWidth(), enabled = !state.busy)
        // One block, so the animated parts that are empty at rest do not each add a gap between the spaced children.
        Column {
            Problem(state.problem)
            Busy(state.busy, R.string.onboarding_reaching)
            ActionButton(stringResource(R.string.onboarding_paste_heading), { typing = !typing }, Modifier.fillMaxWidth(), kind = ActionKind.QUIET)
            AnimatedVisibility(visible = typing, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                Column(Modifier.padding(top = 14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Field(
                        link,
                        label = stringResource(R.string.onboarding_link_label),
                        hint = stringResource(R.string.onboarding_link_hint),
                        modifier = Modifier.inViewWhileTyping(),
                    )
                    Field(
                        host,
                        label = stringResource(R.string.onboarding_address_label),
                        hint = stringResource(R.string.onboarding_address_hint),
                        modifier = Modifier.inViewWhileTyping(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    )
                    ActionButton(
                        stringResource(R.string.action_continue),
                        onClick = { onPaste(link.text.toString(), host.text.toString().ifBlank { null }) },
                        enabled = link.text.isNotBlank() && !state.busy,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}

/**
 * A page whose [content] sits in the middle of the height left under [top], which stays at the top. All of it scrolls
 * once it is taller than the screen, as on a phone on its side or with the keyboard open.
 */
@Composable
private fun CenteredPage(gap: Dp, top: @Composable () -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    Page {
        // The scroll keeps the page's height as the least one, so the spacers share what is left, or nothing.
        Column(Modifier.widthIn(max = 520.dp).fillMaxHeight().verticalScroll(rememberScrollState())) {
            top()
            Spacer(Modifier.weight(1f))
            Column(Modifier.padding(vertical = gap), verticalArrangement = Arrangement.spacedBy(gap), content = content)
            Spacer(Modifier.weight(1f))
        }
    }
}

/**
 * Keeps all of a field, its label and hint too, above the keyboard while it is typed in. By itself a field scrolls
 * only the line with the cursor into view.
 */
@Composable
private fun Modifier.inViewWhileTyping(): Modifier {
    val requester = remember { BringIntoViewRequester() }
    var focused by remember { mutableStateOf(false) }
    val keyboard = WindowInsets.ime
    val density = LocalDensity.current
    LaunchedEffect(focused, keyboard, density) {
        if (!focused) return@LaunchedEffect
        // The keyboard slides in: each height starts over, and the last one is seen through.
        snapshotFlow { keyboard.getBottom(density) }.collectLatest {
            withFrameNanos {} // The page is laid out for this height in the frame that is under way.
            requester.bringIntoView()
        }
    }
    return bringIntoViewRequester(requester).onFocusChanged { focused = it.hasFocus }
}

/** The app's name, and the way to Settings before there is a map to reach it from: the language can be changed first. */
@Composable
private fun TopRow(onSettings: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(R.string.app_name), style = CabType.title, color = Cab.colors.accent, modifier = Modifier.weight(1f))
        PageButton(settingsWords(), onSettings) { SettingsGlyph(it, 24.dp) }
    }
}

/** The pairing no longer works: the PC removed this device, or its identity changed. Only pairing again helps. */
@Composable
fun RepairScreen(pcName: String, reason: String, onPairAgain: () -> Unit, onOpenMaps: (() -> Unit)?) {
    CenteredPage(gap = 12.dp) {
        Text(pcName, style = CabType.screen)
        Text(reason, color = StatusColors.problem)
        ActionButton(stringResource(R.string.repair_pair_again), onPairAgain, Modifier.fillMaxWidth())
        if (onOpenMaps != null) {
            ActionButton(stringResource(R.string.repair_open_maps), onOpenMaps, Modifier.fillMaxWidth(), kind = ActionKind.QUIET)
        }
    }
}

/** A spinner and what is happening, easing in while the app waits on the PC. */
@Composable
private fun Busy(busy: Boolean, words: Int) {
    AnimatedVisibility(visible = busy, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
        Row(Modifier.padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            BusyRing()
            Text(stringResource(words))
        }
    }
}

/** One numbered line of the pairing instructions. */
@Composable
private fun Step(number: Int, text: Int) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
        Box(Modifier.size(28.dp).background(Cab.colors.accentSoft, CabShapes.inner), contentAlignment = Alignment.Center) {
            Text(number.toString(), style = CabType.label, color = Cab.colors.onAccentSoft)
        }
        Text(stringResource(text), modifier = Modifier.weight(1f).padding(top = 2.dp))
    }
}

@Composable
fun ScanScreen(onCode: (String) -> Unit, onCancel: () -> Unit) {
    // Over the camera picture the panels are dark in either theme, so white words always read.
    val panel = Brand.CabNavy.copy(alpha = 0.8f)
    Box(Modifier.fillMaxSize()) {
        QrScanner(onCode = onCode, modifier = Modifier.fillMaxSize())
        ScanFrame(Modifier.align(Alignment.Center))
        Column(
            Modifier.fillMaxSize().safeDrawingPadding().padding(24.dp),
            verticalArrangement = Arrangement.SpaceBetween,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Panel(color = panel, shape = CabShapes.button) {
                Text(stringResource(R.string.scan_hint), style = CabType.heading, modifier = Modifier.padding(horizontal = 20.dp, vertical = 14.dp), color = Color.White)
            }
            ActionButton(stringResource(R.string.action_cancel), onCancel, kind = ActionKind.QUIET)
        }
    }
}

/** Four teal corners: where to hold the code. */
@Composable
private fun ScanFrame(modifier: Modifier) {
    Canvas(modifier.size(220.dp)) {
        val line = 5.dp.toPx()
        val arm = size.width * 0.16f
        val round = 18.dp.toPx()
        for (quarter in 0..3) {
            rotate(quarter * 90f) {
                val corner = Path().apply {
                    moveTo(line / 2, round + arm)
                    lineTo(line / 2, round)
                    quadraticTo(line / 2, line / 2, round, line / 2)
                    lineTo(round + arm, line / 2)
                }
                drawPath(corner, Brand.NavigationTeal, style = Stroke(line, cap = StrokeCap.Round))
            }
        }
    }
}

@Composable
fun ConfirmScreen(offer: PairingOffer, state: AppUiState, onConfirm: () -> Unit, onCancel: () -> Unit) {
    CenteredPage(gap = 12.dp) {
        Text(stringResource(R.string.confirm_title, offer.serverName), style = CabType.screen)
        Text(
            stringResource(R.string.confirm_body),
            color = Cab.colors.inkQuiet,
        )
        Text(
            stringResource(R.string.confirm_address, offer.link.host, offer.link.port),
            style = CabType.note,
            color = Cab.colors.inkQuiet,
        )
        Column {
            Problem(state.problem)
            Busy(state.busy, R.string.confirm_waiting)
        }
        ActionButton(stringResource(R.string.confirm_pair), onConfirm, Modifier.fillMaxWidth(), enabled = !state.busy)
        // Also while the PC is being asked: nobody may be there to answer.
        ActionButton(stringResource(R.string.action_cancel), onCancel, Modifier.fillMaxWidth(), kind = ActionKind.QUIET)
    }
}

@Composable
fun PermissionScreen(
    state: AppUiState,
    /** Android does not ask any more: [onRequest] opens its settings. */
    onlyInSettings: Boolean,
    onRequest: () -> Unit,
    /** Leads to the maps already on this device, which need no PC; null while there are none. */
    onOpenMaps: (() -> Unit)?,
    onSettings: () -> Unit,
) {
    CenteredPage(gap = 12.dp, top = { TopRow(onSettings) }) {
        Text(stringResource(R.string.permission_title), style = CabType.screen)
        Text(
            stringResource(R.string.permission_body),
            color = Cab.colors.inkQuiet,
        )
        Problem(state.problem)
        ActionButton(
            stringResource(if (onlyInSettings) R.string.permission_open_settings else R.string.action_continue),
            onRequest,
            Modifier.fillMaxWidth(),
        )
        if (onOpenMaps != null) {
            ActionButton(stringResource(R.string.repair_open_maps), onOpenMaps, Modifier.fillMaxWidth(), kind = ActionKind.QUIET)
        }
    }
}
