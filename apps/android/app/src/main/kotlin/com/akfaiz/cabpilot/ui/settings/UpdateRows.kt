package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.LinkRow
import com.akfaiz.cabpilot.ui.components.Problem
import com.akfaiz.cabpilot.ui.components.ProgressBar
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SwitchRow
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.updates.UpdateUiState

/** A newer version of the app, at the top of Settings while there is one. */
@Composable
internal fun UpdateCard(version: String, state: UpdateUiState, onUpdate: () -> Unit, onCancel: () -> Unit) {
    val browser = LocalUriHandler.current
    InfoCard {
        Text(stringResource(R.string.update_available, version), style = CabType.title)
        val progress = state.progress
        if (progress != null) {
            Text(stringResource(R.string.update_downloading, (progress * 100).toInt()), style = CabType.note, color = Cab.colors.inkQuiet)
            ProgressBar({ progress }, Modifier.padding(vertical = 10.dp))
            ActionButton(stringResource(R.string.action_cancel), onCancel, kind = ActionKind.QUIET)
        } else {
            Text(stringResource(R.string.update_available_note), style = CabType.note, color = Cab.colors.inkQuiet)
            Problem(state.problem)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                ActionButton(stringResource(R.string.update_install), onUpdate, enabled = !state.checking)
                ActionButton(stringResource(R.string.update_notes), { runCatching { browser.openUri("$RELEASES/tag/v$version") } }, kind = ActionKind.QUIET)
            }
        }
    }
}

/** Among the rows of About: whether to look for newer versions, and to look now. */
@Composable
internal fun UpdateRows(automatic: Boolean, state: UpdateUiState, onAutomatic: (Boolean) -> Unit, onCheck: () -> Unit) {
    SwitchRow(stringResource(R.string.update_automatic), stringResource(R.string.update_automatic_note), automatic, onAutomatic)
    // With a newer version its card says the rest.
    if (state.offered == null) {
        RowLine()
        val note = when {
            state.checking -> stringResource(R.string.update_checking)
            state.problem != null -> state.problem.asString()
            state.checked -> stringResource(R.string.update_current)
            else -> null
        }
        LinkRow(stringResource(R.string.update_check), note, onCheck)
    }
}

private const val RELEASES = "https://github.com/akfaiz/CabPilot/releases"
