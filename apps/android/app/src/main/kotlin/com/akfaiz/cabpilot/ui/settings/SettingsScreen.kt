package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.ScreenHeader

@Composable
fun SettingsScreen(
    settings: AppSettings,
    paired: PairedInfo?,
    version: String,
    onTheme: (ThemeMode) -> Unit,
    onKeepScreenOn: (Boolean) -> Unit,
    onHeadingUp: (Boolean) -> Unit,
    onForget: () -> Unit,
    onBack: () -> Unit,
) {
    var confirmingForget by rememberSaveable { mutableStateOf(false) }
    Page {
        Column(Modifier.fillMaxSize().widthIn(max = 640.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            ScreenHeader(stringResource(R.string.settings_title), onBack)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Heading(R.string.settings_appearance)
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(stringResource(R.string.settings_theme), style = MaterialTheme.typography.titleMedium)
                    Text(stringResource(R.string.settings_theme_note), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Row(Modifier.selectableGroup(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (mode in ThemeMode.entries) {
                        FilterChip(
                            selected = settings.theme == mode,
                            onClick = { onTheme(mode) },
                            label = { Text(stringResource(themeName(mode))) },
                            modifier = Modifier.heightIn(min = 48.dp),
                        )
                    }
                }
                HorizontalDivider()
                Heading(R.string.settings_display)
                SwitchRow(R.string.settings_keep_awake, R.string.settings_keep_awake_note, settings.keepScreenOn, onKeepScreenOn)
                SwitchRow(R.string.settings_heading_up, R.string.settings_heading_up_note, settings.headingUp, onHeadingUp)
                if (paired != null) {
                    HorizontalDivider()
                    Heading(R.string.settings_pc_heading)
                    Text(paired.displayName, style = MaterialTheme.typography.titleMedium)
                    Text(stringResource(R.string.settings_forget_note), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(
                        onClick = { confirmingForget = true },
                        colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                    ) { Text(stringResource(R.string.settings_forget)) }
                }
                HorizontalDivider()
                Heading(R.string.settings_about)
                Text(stringResource(R.string.settings_version, version), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    if (confirmingForget) {
        AlertDialog(
            onDismissRequest = { confirmingForget = false },
            title = { Text(stringResource(R.string.settings_forget_title)) },
            text = { Text(stringResource(R.string.settings_forget_note)) },
            confirmButton = {
                TextButton(onClick = { confirmingForget = false; onForget() }) {
                    Text(stringResource(R.string.settings_forget_confirm), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { confirmingForget = false }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}

private fun themeName(mode: ThemeMode): Int = when (mode) {
    ThemeMode.SYSTEM -> R.string.theme_system
    ThemeMode.LIGHT -> R.string.theme_light
    ThemeMode.DARK -> R.string.theme_dark
}

@Composable
private fun Heading(id: Int) {
    Text(stringResource(id), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold)
}

@Composable
private fun SwitchRow(title: Int, note: Int, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).selectable(selected = checked, role = Role.Switch, onClick = { onChange(!checked) }),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(title), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(note), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = checked, onCheckedChange = null)
    }
}
