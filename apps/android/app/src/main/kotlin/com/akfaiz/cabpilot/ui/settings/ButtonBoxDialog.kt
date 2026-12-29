package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.ButtonFace
import com.akfaiz.cabpilot.ui.components.ButtonGrid
import com.akfaiz.cabpilot.ui.components.CardFace
import com.akfaiz.cabpilot.ui.components.CheckGlyph
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.buttonGroupName
import com.akfaiz.cabpilot.ui.components.face
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType

/** The order of the buttons on the panel, from Settings, where the panel itself is not seen. */
@Composable
internal fun ButtonBoxDialog(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit, onDismiss: () -> Unit) {
    var adding by rememberSaveable { mutableStateOf(false) }
    ButtonsDialog(
        stringResource(R.string.settings_button_box), onDismiss,
        actions = {
            ActionButton(stringResource(R.string.button_box_add), { adding = true }, kind = ActionKind.QUIET)
            ActionButton(stringResource(R.string.action_done), onDismiss)
        },
    ) { ButtonGridEditor(shown, onChange, Modifier.weight(1f, fill = false).padding(start = 8.dp, end = 8.dp, top = 14.dp)) }
    if (adding) AddButtonsDialog(shown, onChange, onDismiss = { adding = false })
}

/**
 * The buttons that are not on the panel yet, by what they belong to. A press puts one after the others on the panel. It stays
 * here with a tick until this is closed, so that nothing moves under the finger and a second press takes it back.
 */
@Composable
internal fun AddButtonsDialog(shown: List<BoxButton>, onChange: (List<BoxButton>) -> Unit, onDismiss: () -> Unit) {
    val offered = BoxButton.fromKeys(rememberSaveable { BoxButton.toKeys(BoxButton.entries - shown.toSet()) })
    ButtonsDialog(stringResource(R.string.button_box_add), onDismiss, actions = { ActionButton(stringResource(R.string.action_done), onDismiss) }) {
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(start = 18.dp, end = 18.dp, bottom = 18.dp)) {
            if (offered.isEmpty()) Text(stringResource(R.string.button_box_all_shown), Modifier.padding(top = 18.dp), color = Cab.colors.inkQuiet)
            for ((group, buttons) in offered.groupBy { it.group }.toSortedMap()) {
                SectionTitle(stringResource(buttonGroupName(group)), Modifier.padding(top = 14.dp, bottom = 8.dp))
                ButtonGrid(buttons) { button -> OfferedButton(button, button in shown) { added -> onChange(if (added) shown + button else shown - button) } }
            }
        }
    }
}

@Composable
private fun OfferedButton(button: BoxButton, added: Boolean, onAdded: (Boolean) -> Unit) {
    val colors = Cab.colors
    val ink = if (added) colors.onAccentSoft else colors.ink
    Box(
        Modifier.face(CabShapes.button, if (added) colors.accentSoft else colors.soft).toggleable(added, role = Role.Checkbox, onValueChange = onAdded),
        contentAlignment = Alignment.Center,
    ) {
        ButtonFace(button, ink)
        if (added) Box(Modifier.align(Alignment.TopEnd).padding(5.dp)) { CheckGlyph(ink, 16.dp) }
    }
}

/** A dialog as wide as the panel gets. On a phone on its side the [actions] stand by the title, to leave the height to the buttons. */
@Composable
private fun ButtonsDialog(title: String, onDismiss: () -> Unit, actions: @Composable () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BoxWithConstraints(Modifier.padding(16.dp)) {
            val short = maxHeight < 420.dp && maxWidth > 480.dp * LocalDensity.current.fontScale
            CardFace(CabShapes.card, Modifier.widthIn(max = if (short) 640.dp else 480.dp), elevation = 16.dp) {
                Column {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = if (short) 8.dp else 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(title, Modifier.weight(1f), style = CabType.title)
                        if (short) actions()
                    }
                    RowLine()
                    content()
                    if (!short) {
                        RowLine()
                        FlowRow(
                            Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) { actions() }
                    }
                }
            }
        }
    }
}
