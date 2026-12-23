package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.DropdownRow
import com.akfaiz.cabpilot.ui.components.InfoCard
import com.akfaiz.cabpilot.ui.components.LinkRow
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.Question
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.RowsCard
import com.akfaiz.cabpilot.ui.components.ScreenHeader
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.Segments
import com.akfaiz.cabpilot.ui.components.SwitchRow
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

@Composable
fun SettingsScreen(
    settings: AppSettings,
    paired: PairedInfo?,
    version: String,
    onTheme: (ThemeMode) -> Unit,
    onLayout: (MapLayout) -> Unit,
    onScreenMode: (ScreenMode) -> Unit,
    onDashboardStyle: (DashboardStyle) -> Unit,
    onWidgetShown: (TelemetryWidget, Boolean) -> Unit,
    onKeepScreenOn: (Boolean) -> Unit,
    onHeadingUp: (Boolean) -> Unit,
    onShowSecretRoads: (Boolean) -> Unit,
    onShowTrafficLights: (Boolean) -> Unit,
    onLanguage: (AppLanguage) -> Unit,
    /** Leads to the map library; null while there is no map open to come back to, when the library is Home itself. */
    onMaps: (() -> Unit)?,
    onForget: () -> Unit,
    onBack: () -> Unit,
) {
    var confirmingForget by rememberSaveable { mutableStateOf(false) }
    Page {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ScreenHeader(stringResource(R.string.settings_title), onBack)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (onMaps != null) {
                    RowsCard { LinkRow(stringResource(R.string.maps_title), stringResource(R.string.settings_maps_note), onMaps) }
                }
                SectionTitle(stringResource(R.string.settings_appearance))
                InfoCard {
                    Text(stringResource(R.string.settings_theme), style = CabType.heading)
                    Note(R.string.settings_theme_note)
                    Segments(ThemeMode.entries, settings.theme, onTheme, Modifier.padding(top = 6.dp)) { stringResource(themeName(it)) }
                }
                // Before a PC is paired there is no map, so what only changes the map is left out.
                if (paired != null) {
                    InfoCard {
                        val dashboard = settings.screenMode == ScreenMode.DASHBOARD
                        Text(stringResource(R.string.settings_screen_mode), style = CabType.heading)
                        Note(if (dashboard) R.string.settings_screen_mode_dashboard_note else R.string.settings_screen_mode_map_note)
                        Segments(ScreenMode.entries, settings.screenMode, onScreenMode, Modifier.padding(top = 6.dp)) { stringResource(screenModeName(it)) }
                    }
                    if (settings.screenMode == ScreenMode.DASHBOARD) InfoCard {
                        Text(stringResource(R.string.settings_dashboard_style), style = CabType.heading)
                        Note(R.string.settings_dashboard_style_note)
                        Segments(DashboardStyle.entries, settings.dashboardStyle, onDashboardStyle, Modifier.padding(top = 6.dp)) { stringResource(dashboardStyleName(it)) }
                    }
                    // The layout is how the readings stand on the map: the dashboard has a look of its own.
                    if (settings.screenMode == ScreenMode.MAP) InfoCard {
                        Text(stringResource(R.string.settings_layout), style = CabType.heading)
                        Note(R.string.settings_layout_note)
                        Segments(MapLayout.entries, settings.layout, onLayout, Modifier.padding(top = 6.dp)) { stringResource(layoutName(it)) }
                    }
                    SectionTitle(stringResource(R.string.settings_widgets))
                    RowsCard {
                        val drawn = TelemetryWidget.entries.filter { settings.screenMode == ScreenMode.DASHBOARD || !it.dashboardOnly }
                        for ((index, widget) in drawn.withIndex()) {
                            if (index > 0) RowLine()
                            SwitchRow(stringResource(widgetName(widget)), widgetNote(widget)?.let { stringResource(it) }, widget !in settings.hiddenWidgets, { onWidgetShown(widget, it) })
                        }
                    }
                    Note(R.string.settings_widgets_note)
                }
                SectionTitle(stringResource(R.string.settings_language))
                // Each language is written in itself, so it can be found in any language.
                RowsCard {
                    DropdownRow(AppLanguage.entries, settings.language, onLanguage) { stringResource(languageName(it)) }
                }
                Note(R.string.settings_language_note)
                if (paired != null) {
                    SectionTitle(stringResource(R.string.settings_display))
                    RowsCard {
                        SwitchRow(stringResource(R.string.settings_keep_awake), stringResource(R.string.settings_keep_awake_note), settings.keepScreenOn, onKeepScreenOn)
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_heading_up), stringResource(R.string.settings_heading_up_note), settings.headingUp, onHeadingUp)
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_secret_roads), stringResource(R.string.settings_secret_roads_note), settings.showSecretRoads, onShowSecretRoads)
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_traffic_lights), stringResource(R.string.settings_traffic_lights_note), settings.showTrafficLights, onShowTrafficLights)
                    }
                    SectionTitle(stringResource(R.string.settings_pc_heading))
                    InfoCard {
                        Text(paired.displayName, style = CabType.heading)
                        Note(R.string.settings_forget_note)
                        ActionButton(stringResource(R.string.settings_forget), { confirmingForget = true }, Modifier.padding(top = 8.dp), kind = ActionKind.DANGER)
                    }
                }
                SectionTitle(stringResource(R.string.settings_about))
                InfoCard { Text(stringResource(R.string.settings_version, version)) }
            }
        }
    }
    if (confirmingForget) {
        Question(
            title = stringResource(R.string.settings_forget_title),
            body = stringResource(R.string.settings_forget_note),
            confirm = stringResource(R.string.settings_forget_confirm),
            onConfirm = { confirmingForget = false; onForget() },
            onDismiss = { confirmingForget = false },
        )
    }
}

@Composable
private fun Note(id: Int, modifier: Modifier = Modifier) {
    Text(stringResource(id), modifier, style = CabType.note, color = Cab.colors.inkQuiet)
}

private fun languageName(language: AppLanguage): Int = when (language) {
    AppLanguage.SYSTEM -> R.string.language_system
    AppLanguage.ENGLISH -> R.string.language_english
    AppLanguage.INDONESIAN -> R.string.language_indonesian
}

private fun screenModeName(mode: ScreenMode): Int = when (mode) {
    ScreenMode.MAP -> R.string.screen_mode_map
    ScreenMode.DASHBOARD -> R.string.screen_mode_dashboard
}

private fun dashboardStyleName(style: DashboardStyle): Int = when (style) {
    DashboardStyle.DIGITAL -> R.string.dashboard_style_digital
    DashboardStyle.RETRO -> R.string.dashboard_style_retro
}

private fun layoutName(layout: MapLayout): Int = when (layout) {
    MapLayout.DIGITAL -> R.string.layout_digital
    MapLayout.MINIMALIST -> R.string.layout_minimalist
    MapLayout.CLASSIC -> R.string.layout_classic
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
}

/** What goes with a widget that its name does not say. */
private fun widgetNote(widget: TelemetryWidget): Int? = when (widget) {
    TelemetryWidget.FUEL -> R.string.widget_fuel_note
    TelemetryWidget.BREAK -> R.string.widget_break_note
    TelemetryWidget.SLEEP -> R.string.widget_sleep_note
    TelemetryWidget.GAME_TIME -> R.string.widget_game_time_note
    TelemetryWidget.CRUISE -> R.string.widget_cruise_note
    TelemetryWidget.WARNINGS -> R.string.widget_warnings_note
    TelemetryWidget.DAMAGE -> R.string.widget_damage_note
    TelemetryWidget.JOB -> R.string.widget_job_note
    TelemetryWidget.EVENTS -> R.string.widget_events_note
    TelemetryWidget.SIGNALS -> R.string.widget_signals_note
    TelemetryWidget.BRAKES -> R.string.widget_brakes_note
    TelemetryWidget.COOLANT -> R.string.widget_coolant_note
    else -> null
}

private fun themeName(mode: ThemeMode): Int = when (mode) {
    ThemeMode.SYSTEM -> R.string.theme_system
    ThemeMode.LIGHT -> R.string.theme_light
    ThemeMode.DARK -> R.string.theme_dark
}
