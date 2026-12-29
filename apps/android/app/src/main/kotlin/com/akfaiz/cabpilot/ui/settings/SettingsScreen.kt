package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.UnitsChoice
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.MapType
import com.akfaiz.cabpilot.core.domain.MapZoom
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.core.domain.ScreenMode
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.ThemeMode
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.asString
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
import com.akfaiz.cabpilot.ui.components.SliderRow
import com.akfaiz.cabpilot.ui.components.SwitchRow
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.pageEnd
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.updates.UpdateUiState

/** The navigation mode as the PC has it: it is kept there and not on this device. */
data class NavigationSetting(
    /** Null while it cannot be changed. */
    val mode: NavigationMode?,
    val connected: Boolean,
    /** The PC has told of its route, so a mode that is missing is one it does not know. */
    val known: Boolean,
    /** Why the PC did not take the last one chosen. */
    val problem: UiText?,
)

@Composable
fun SettingsScreen(
    settings: AppSettings,
    paired: PairedInfo?,
    version: String,
    onTheme: (ThemeMode) -> Unit,
    onLayout: (MapLayout) -> Unit,
    onScreenMode: (ScreenMode) -> Unit,
    onDashboardStyle: (DashboardStyle) -> Unit,
    onUnits: (UnitsChoice) -> Unit,
    onWidgetShown: (TelemetryWidget, Boolean) -> Unit,
    onKeepScreenOn: (Boolean) -> Unit,
    onHeadingUp: (Boolean) -> Unit,
    onShowSecretRoads: (Boolean) -> Unit,
    onShowTrafficLights: (Boolean) -> Unit,
    onMapType: (MapType) -> Unit,
    onMapZoom: (Int) -> Unit,
    onButtonBox: (List<BoxButton>) -> Unit,
    onVoice: (VoiceSettings) -> Unit,
    onLanguage: (AppLanguage) -> Unit,
    navigation: NavigationSetting,
    onNavigationMode: (NavigationMode) -> Unit,
    /** Leads to the map library; null while there is no map open to come back to, when the library is Home itself. */
    onMaps: (() -> Unit)?,
    update: UpdateUiState,
    onUpdate: () -> Unit,
    onCancelUpdate: () -> Unit,
    onCheckForUpdate: () -> Unit,
    onAutomaticUpdateCheck: (Boolean) -> Unit,
    onLicenses: () -> Unit,
    onForget: () -> Unit,
    onBack: () -> Unit,
) {
    var confirmingForget by rememberSaveable { mutableStateOf(false) }
    var choosingWidgets by rememberSaveable { mutableStateOf(false) }
    var choosingButtons by rememberSaveable { mutableStateOf(false) }
    val browser = LocalUriHandler.current
    val dashboard = settings.screenMode == ScreenMode.DASHBOARD
    val widgets = TelemetryWidget.entries.filter { dashboard || !it.dashboardOnly }
    Page(toEdge = true) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ScreenHeader(stringResource(R.string.settings_title), onBack)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = pageEnd()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (update.offered != null) UpdateCard(update.offered, update, onUpdate, onCancelUpdate)
                if (onMaps != null) {
                    RowsCard { LinkRow(stringResource(R.string.settings_maps), stringResource(R.string.settings_maps_note), onMaps) }
                }
                // Before a PC is paired there is nothing to drive with, so what only changes that is left out.
                if (paired != null) {
                    SectionTitle(stringResource(R.string.settings_driving))
                    RowsCard {
                        SegmentsRow(
                            stringResource(R.string.settings_screen_mode),
                            stringResource(if (dashboard) R.string.settings_screen_mode_dashboard_note else R.string.settings_screen_mode_map_note),
                            ScreenMode.entries, settings.screenMode, onScreenMode,
                        ) { stringResource(screenModeName(it)) }
                        RowLine()
                        // The layout is how the readings stand on the map: the dashboard has a look of its own.
                        if (dashboard) {
                            SegmentsRow(stringResource(R.string.settings_dashboard_style), null, DashboardStyle.entries, settings.dashboardStyle, onDashboardStyle) { stringResource(dashboardStyleName(it)) }
                        } else {
                            SegmentsRow(stringResource(R.string.settings_layout), stringResource(R.string.settings_layout_note), MapLayout.entries, settings.layout, onLayout) { stringResource(layoutName(it)) }
                        }
                        RowLine()
                        LinkRow(
                            stringResource(R.string.settings_widgets),
                            stringResource(R.string.settings_widgets_count, widgets.count { it in settings.widgets }, widgets.size),
                            { choosingWidgets = true },
                        )
                        RowLine()
                        LinkRow(
                            stringResource(R.string.settings_button_box),
                            stringResource(R.string.settings_button_box_count, settings.buttonBox.size, BoxButton.entries.size),
                            { choosingButtons = true },
                        )
                    }
                    SectionTitle(stringResource(R.string.settings_map))
                    RowsCard {
                        SegmentsRow(
                            stringResource(R.string.settings_map_type), stringResource(R.string.settings_map_type_note),
                            MapType.entries, settings.mapType, onMapType,
                        ) { stringResource(mapTypeName(it)) }
                        RowLine()
                        SliderRow(
                            stringResource(R.string.settings_map_zoom), stringResource(R.string.settings_map_zoom_note),
                            MapZoom.Steps, settings.mapZoom, MapZoom.DEFAULT, onMapZoom,
                        ) { stringResource(R.string.fuel_percent, it) }
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_heading_up), stringResource(R.string.settings_heading_up_note), settings.headingUp, onHeadingUp)
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_secret_roads), stringResource(R.string.settings_secret_roads_note), settings.showSecretRoads, onShowSecretRoads)
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_traffic_lights), stringResource(R.string.settings_traffic_lights_note), settings.showTrafficLights, onShowTrafficLights)
                    }
                    SectionTitle(stringResource(R.string.settings_navigation))
                    RowsCard {
                        SegmentsRow(
                            stringResource(R.string.settings_navigation_mode),
                            navigation.problem?.asString() ?: stringResource(navigationNote(navigation)),
                            NavigationMode.choices, navigation.mode, onNavigationMode, enabled = navigation.mode != null,
                        ) { stringResource(navigationModeName(it)) }
                        RowLine()
                        VoiceRows(settings.voice, settings.units.unitsFor(GameKind.UNKNOWN), onVoice)
                    }
                }
                SectionTitle(stringResource(R.string.settings_app))
                RowsCard {
                    val themeNote = if (paired != null && dashboard) stringResource(R.string.settings_theme_dashboard_note) else null
                    SegmentsRow(stringResource(R.string.settings_theme), themeNote, ThemeMode.entries, settings.theme, onTheme) { stringResource(themeName(it)) }
                    RowLine()
                    // Each language is written in itself, so it can be found in any language.
                    DropdownRow(stringResource(R.string.settings_language), AppLanguage.entries, settings.language, onLanguage) { stringResource(languageName(it)) }
                    if (paired != null) {
                        RowLine()
                        SegmentsRow(
                            stringResource(R.string.settings_units),
                            stringResource(R.string.settings_units_note),
                            UnitsChoice.entries, settings.units, onUnits,
                        ) { stringResource(unitsName(it)) }
                        RowLine()
                        SwitchRow(stringResource(R.string.settings_keep_awake), null, settings.keepScreenOn, onKeepScreenOn)
                    }
                }
                if (paired != null) {
                    SectionTitle(stringResource(R.string.settings_pc_heading))
                    InfoCard {
                        FlowRow(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                            itemVerticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(paired.displayName, Modifier.padding(end = 16.dp), style = CabType.heading)
                            ActionButton(stringResource(R.string.settings_forget), { confirmingForget = true }, kind = ActionKind.DANGER)
                        }
                    }
                }
                SectionTitle(stringResource(R.string.settings_about))
                RowsCard {
                    Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(stringResource(R.string.settings_version, version), style = CabType.heading)
                        Text(stringResource(R.string.settings_about_note), style = CabType.note, color = Cab.colors.inkQuiet)
                    }
                    RowLine()
                    if (update.supported) {
                        UpdateRows(settings.checkForUpdates, update, onAutomaticUpdateCheck, onCheckForUpdate)
                        RowLine()
                    }
                    LinkRow(stringResource(R.string.settings_licenses), stringResource(R.string.settings_licenses_note), onLicenses)
                    RowLine()
                    // A device without a browser cannot open it; the address is there to read.
                    LinkRow(stringResource(R.string.settings_source), SOURCE_CODE.removePrefix("https://"), { runCatching { browser.openUri(SOURCE_CODE) } })
                }
            }
        }
    }
    if (choosingWidgets) {
        WidgetsDialog(widgets, settings.widgets, TelemetryWidget.defaults(settings.screenMode), onWidgetShown, onDismiss = { choosingWidgets = false })
    }
    if (choosingButtons) ButtonBoxDialog(settings.buttonBox, onButtonBox, onDismiss = { choosingButtons = false })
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

private const val SOURCE_CODE = "https://github.com/akfaiz/CabPilot"

/** From this width on, at the normal text size, the choices of a [SegmentsRow] stand beside its name. */
private val SegmentsBeside = 600.dp

/** A setting with a few short choices, all in sight: under its name, or beside it where the page is wide, as on a phone on its side. */
@Composable
internal fun <T> SegmentsRow(title: String, note: String?, options: List<T>, selected: T?, onSelect: (T) -> Unit, enabled: Boolean = true, words: @Composable (T) -> String) {
    val name: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = CabType.heading)
            if (note != null) Text(note, style = CabType.note, color = Cab.colors.inkQuiet)
        }
    }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        if (maxWidth >= SegmentsBeside * LocalDensity.current.fontScale) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                name(Modifier.weight(1f))
                Segments(options, selected, onSelect, Modifier.weight(1.3f), enabled, words)
            }
        } else {
            Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                name(Modifier.fillMaxWidth())
                Segments(options, selected, onSelect, enabled = enabled, words = words)
            }
        }
    }
}

private fun languageName(language: AppLanguage): Int = when (language) {
    AppLanguage.SYSTEM -> R.string.language_system
    AppLanguage.ENGLISH -> R.string.language_english
    AppLanguage.INDONESIAN -> R.string.language_indonesian
    AppLanguage.GERMAN -> R.string.language_german
    AppLanguage.PORTUGUESE_BRAZIL -> R.string.language_portuguese_brazil
}

private fun navigationModeName(mode: NavigationMode): Int = when (mode) {
    // Unknown is not among the choices.
    NavigationMode.BEST, NavigationMode.UNKNOWN -> R.string.navigation_mode_best
    NavigationMode.SHORTEST -> R.string.navigation_mode_shortest
    NavigationMode.SMALL_ROADS -> R.string.navigation_mode_small_roads
}

/** What the mode does, or why it cannot be chosen now. */
private fun navigationNote(navigation: NavigationSetting): Int = when (navigation.mode) {
    NavigationMode.BEST -> R.string.navigation_mode_best_note
    NavigationMode.SHORTEST -> R.string.navigation_mode_shortest_note
    NavigationMode.SMALL_ROADS -> R.string.navigation_mode_small_roads_note
    NavigationMode.UNKNOWN -> R.string.navigation_mode_unknown_note
    null -> if (navigation.connected && navigation.known) R.string.navigation_mode_old_pc_note else R.string.navigation_mode_offline_note
}

private fun screenModeName(mode: ScreenMode): Int = when (mode) {
    ScreenMode.MAP -> R.string.screen_mode_map
    ScreenMode.DASHBOARD -> R.string.screen_mode_dashboard
}

private fun unitsName(units: UnitsChoice): Int = when (units) {
    UnitsChoice.GAME -> R.string.units_game
    UnitsChoice.METRIC -> R.string.units_metric
    UnitsChoice.IMPERIAL -> R.string.units_imperial
}

private fun mapTypeName(type: MapType): Int = when (type) {
    MapType.PLAIN -> R.string.map_type_plain
    MapType.ELEVATION -> R.string.map_type_elevation
    MapType.TERRAIN -> R.string.map_type_terrain
}

private fun dashboardStyleName(style: DashboardStyle): Int = when (style) {
    DashboardStyle.MODERN -> R.string.dashboard_style_modern
    DashboardStyle.RETRO -> R.string.dashboard_style_retro
}

private fun layoutName(layout: MapLayout): Int = when (layout) {
    MapLayout.DIGITAL -> R.string.layout_digital
    MapLayout.MINIMALIST -> R.string.layout_minimalist
    MapLayout.CLASSIC -> R.string.layout_classic
}

private fun themeName(mode: ThemeMode): Int = when (mode) {
    ThemeMode.SYSTEM -> R.string.theme_system
    ThemeMode.LIGHT -> R.string.theme_light
    ThemeMode.DARK -> R.string.theme_dark
}
