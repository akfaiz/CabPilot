package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.Panel
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.SwitchRow
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

/** Which of the [widgets] the driving screen shows; [defaults] are those it starts with. A switch acts at once, so there is nothing to save or to take back. */
@Composable
internal fun WidgetsDialog(widgets: List<TelemetryWidget>, shown: Set<TelemetryWidget>, defaults: Set<TelemetryWidget>, onShown: (TelemetryWidget, Boolean) -> Unit, onDismiss: () -> Unit) {
    // Its own width: the usual one breaks the notes in two on a phone.
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BoxWithConstraints(Modifier.padding(16.dp)) {
            // On a phone on its side the buttons stand by the title, to leave the height to the list.
            val short = maxHeight < 420.dp && maxWidth > 480.dp * LocalDensity.current.fontScale
            Panel(Modifier.widthIn(max = if (short) 640.dp else 480.dp), elevation = 16.dp) {
                Column {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = if (short) 8.dp else 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(stringResource(R.string.settings_widgets), Modifier.weight(1f), style = CabType.title)
                        if (short) Buttons(widgets, shown, defaults, onShown, onDismiss)
                    }
                    RowLine()
                    // The title and the buttons stay in sight, whatever the height.
                    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                        for (group in Groups) {
                            SectionTitle(stringResource(group), Modifier.padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 4.dp))
                            for ((index, widget) in widgets.filter { groupName(it) == group }.withIndex()) {
                                if (index > 0) RowLine()
                                SwitchRow(stringResource(widgetName(widget)), widgetNote(widget)?.let { stringResource(it) }, widget in shown, { onShown(widget, it) })
                            }
                        }
                        RowLine()
                        Text(
                            stringResource(R.string.settings_widgets_note), Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
                            style = CabType.note, color = Cab.colors.inkQuiet,
                        )
                    }
                    if (!short) {
                        RowLine()
                        FlowRow(
                            Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) { Buttons(widgets, shown, defaults, onShown, onDismiss) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Buttons(widgets: List<TelemetryWidget>, shown: Set<TelemetryWidget>, defaults: Set<TelemetryWidget>, onShown: (TelemetryWidget, Boolean) -> Unit, onDismiss: () -> Unit) {
    val missing = widgets.filter { it !in shown }
    val changed = widgets.filter { (it in shown) != (it in defaults) }
    ActionButton(stringResource(R.string.settings_widgets_defaults), { for (widget in changed) onShown(widget, widget in defaults) }, kind = ActionKind.QUIET, enabled = changed.isNotEmpty())
    ActionButton(stringResource(R.string.settings_widgets_all), { for (widget in missing) onShown(widget, true) }, kind = ActionKind.QUIET, enabled = missing.isNotEmpty())
    ActionButton(stringResource(R.string.action_done), onDismiss)
}

private val Groups = listOf(R.string.widgets_driving, R.string.widgets_truck, R.string.widgets_trip)

private fun groupName(widget: TelemetryWidget): Int = when (widget) {
    TelemetryWidget.SPEED, TelemetryWidget.SPEED_LIMIT, TelemetryWidget.CRUISE, TelemetryWidget.ENGINE, TelemetryWidget.GEAR -> R.string.widgets_driving
    TelemetryWidget.FUEL, TelemetryWidget.ADBLUE, TelemetryWidget.AIR_PRESSURE, TelemetryWidget.COOLANT, TelemetryWidget.OIL_PRESSURE, TelemetryWidget.BATTERY, TelemetryWidget.SIGNALS, TelemetryWidget.BRAKES, TelemetryWidget.WARNINGS, TelemetryWidget.DAMAGE -> R.string.widgets_truck
    TelemetryWidget.BREAK, TelemetryWidget.SLEEP, TelemetryWidget.GAME_TIME, TelemetryWidget.JOB, TelemetryWidget.EVENTS -> R.string.widgets_trip
}

private fun widgetName(widget: TelemetryWidget): Int = when (widget) {
    TelemetryWidget.SPEED -> R.string.widget_speed
    TelemetryWidget.SPEED_LIMIT -> R.string.widget_speed_limit
    TelemetryWidget.ENGINE -> R.string.widget_engine
    TelemetryWidget.GEAR -> R.string.widget_gear
    TelemetryWidget.FUEL -> R.string.widget_fuel
    TelemetryWidget.BREAK -> R.string.widget_break
    TelemetryWidget.SLEEP -> R.string.widget_sleep
    TelemetryWidget.GAME_TIME -> R.string.widget_game_time
    TelemetryWidget.CRUISE -> R.string.widget_cruise
    TelemetryWidget.WARNINGS -> R.string.widget_warnings
    TelemetryWidget.DAMAGE -> R.string.widget_damage
    TelemetryWidget.JOB -> R.string.widget_job
    TelemetryWidget.EVENTS -> R.string.widget_events
    TelemetryWidget.SIGNALS -> R.string.widget_signals
    TelemetryWidget.BRAKES -> R.string.widget_brakes
    TelemetryWidget.COOLANT -> R.string.widget_coolant
    TelemetryWidget.ADBLUE -> R.string.widget_adblue
    TelemetryWidget.AIR_PRESSURE -> R.string.widget_air_pressure
    TelemetryWidget.OIL_PRESSURE -> R.string.widget_oil_pressure
    TelemetryWidget.BATTERY -> R.string.widget_battery
}

/** What the name of a widget does not say: when it shows, or what it holds. */
private fun widgetNote(widget: TelemetryWidget): Int? = when (widget) {
    TelemetryWidget.CRUISE -> R.string.widget_cruise_note
    TelemetryWidget.SIGNALS -> R.string.widget_signals_note
    TelemetryWidget.BRAKES -> R.string.widget_brakes_note
    TelemetryWidget.WARNINGS -> R.string.widget_warnings_note
    TelemetryWidget.DAMAGE -> R.string.widget_damage_note
    TelemetryWidget.BREAK -> R.string.widget_break_note
    TelemetryWidget.SLEEP -> R.string.widget_sleep_note
    TelemetryWidget.JOB -> R.string.widget_job_note
    TelemetryWidget.EVENTS -> R.string.widget_events_note
    else -> null
}
