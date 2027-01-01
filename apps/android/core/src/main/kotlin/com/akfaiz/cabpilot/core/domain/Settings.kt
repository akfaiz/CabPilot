package com.akfaiz.cabpilot.core.domain

/** Light, dark, or whichever the device is set to. [key] is what is kept on disk. */
enum class ThemeMode(val key: String) {
    SYSTEM("system"),
    LIGHT("light"),
    DARK("dark"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): ThemeMode = entries.firstOrNull { it.key == key } ?: SYSTEM
    }
}

/**
 * The language of the app's words: the device's own, or one the app has a translation for. [key] is what is kept on
 * disk; [tag] is the BCP 47 tag of the language, or null to follow the device.
 */
enum class AppLanguage(val key: String, val tag: String?) {
    SYSTEM("system", null),
    ENGLISH("en", "en"),
    INDONESIAN("id", "id"),
    GERMAN("de", "de"),
    PORTUGUESE_BRAZIL("pt-BR", "pt-BR"),
    ;

    companion object {
        /** An unknown or missing key means the device's language, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): AppLanguage = entries.firstOrNull { it.key == key } ?: SYSTEM
    }
}

/**
 * What the driving screen is: the map over the whole screen with the readings on it, or a dashboard of two large gauges
 * with a map between them. [key] is what is kept on disk.
 */
enum class ScreenMode(val key: String) {
    MAP("map"),
    DASHBOARD("dashboard"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): ScreenMode = entries.firstOrNull { it.key == key } ?: MAP
    }
}

/** How the ground of the map is drawn: in one color, in the colors for height, or in those with the slopes shaded too. [key] is what is kept on disk. */
enum class MapType(val key: String) {
    PLAIN("plain"),
    ELEVATION("elevation"),
    TERRAIN("terrain"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): MapType = entries.firstOrNull { it.key == key } ?: TERRAIN
    }
}

/** How the dashboard looks. [key] is what is kept on disk. */
enum class DashboardStyle(val key: String) {
    MODERN("modern"),
    RETRO("retro"),
    SIGNS("signs"),
    VFD("vfd"),
    COCKPIT("cockpit"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): DashboardStyle = entries.firstOrNull { it.key == key } ?: MODERN
    }
}

/**
 * How the readings look on the map: as large figures in rings, together on one panel or on a segment display, as small
 * figures among smaller cards and buttons, or as dials with needles. [key] is what is kept on disk.
 */
enum class MapLayout(val key: String) {
    DIGITAL("digital"),
    PANEL("panel"),
    LCD("lcd"),
    MINIMALIST("minimalist"),
    CLASSIC("classic"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): MapLayout = entries.firstOrNull { it.key == key } ?: DIGITAL
    }
}

/**
 * Every look of the driving screen, as the driver picks one: a [layout] of the map or a [style] of the dashboard. It is not
 * kept itself but as the three it is made of, so that going to the dashboard and back finds the map as it was.
 */
enum class DrivingView(val mode: ScreenMode, val layout: MapLayout? = null, val style: DashboardStyle? = null) {
    DIGITAL(ScreenMode.MAP, layout = MapLayout.DIGITAL),
    PANEL(ScreenMode.MAP, layout = MapLayout.PANEL),
    LCD(ScreenMode.MAP, layout = MapLayout.LCD),
    MINIMALIST(ScreenMode.MAP, layout = MapLayout.MINIMALIST),
    CLASSIC(ScreenMode.MAP, layout = MapLayout.CLASSIC),
    MODERN(ScreenMode.DASHBOARD, style = DashboardStyle.MODERN),
    RETRO(ScreenMode.DASHBOARD, style = DashboardStyle.RETRO),
    SIGNS(ScreenMode.DASHBOARD, style = DashboardStyle.SIGNS),
    VFD(ScreenMode.DASHBOARD, style = DashboardStyle.VFD),
    COCKPIT(ScreenMode.DASHBOARD, style = DashboardStyle.COCKPIT),
}

/** One thing the truck tells that is drawn on the map or the dashboard, and that the driver can show or hide on each. [key] is what is kept on disk. */
enum class TelemetryWidget(val key: String) {
    SPEED("speed"),
    SPEED_LIMIT("speed_limit"),
    ENGINE("engine"),
    GEAR("gear"),
    /** The tank, and the card that says it is low. */
    FUEL("fuel"),
    /** The times left to the next mandatory break and until the driver has to sleep. */
    REST("rest"),
    /** The clock of the game, at the top of the map. */
    GAME_TIME("game_time"),
    /** The speed the cruise control holds, by the speed. */
    CRUISE("cruise"),
    /** The dashboard's lamps that are lit. */
    WARNINGS("warnings"),
    DAMAGE("damage"),
    JOB("job"),
    /** A word when a fine, a toll, a crossing by ferry or train, or a delivery happens. */
    EVENTS("events"),
    /** The blinkers, the lights and what the driver locks or lifts of the axles. */
    SIGNALS("signals"),
    /** The engine brake and the retarder. */
    BRAKES("brakes"),
    /** The coolant's temperature. */
    COOLANT("coolant"),
    ADBLUE("adblue"),
    /** The air in the brakes' tank. */
    AIR_PRESSURE("air_pressure"),
    OIL_PRESSURE("oil_pressure"),
    /** The battery that starts the truck, not the one an electric truck drives on. */
    BATTERY("battery"),
    ;

    /** Only the dashboard draws it; the map does not. */
    val dashboardOnly: Boolean get() = this in DASHBOARD_ONLY

    companion object {
        private val DASHBOARD_ONLY = setOf(SIGNALS, BRAKES, COOLANT, ADBLUE, AIR_PRESSURE, OIL_PRESSURE, BATTERY)

        /** What the map shows until the driver chooses: how fast, how much fuel, and what is only there when it happens. The rest of the screen is the road's. */
        val MapDefaults: Set<TelemetryWidget> = setOf(SPEED, SPEED_LIMIT, CRUISE, FUEL, WARNINGS, EVENTS)

        /** What the dashboard shows until the driver chooses: a full one, as a truck's is, with every gauge and lamp, the clock, the times left and the job. The damage is left to who wants it. */
        val DashboardDefaults: Set<TelemetryWidget> = setOf(
            SPEED, SPEED_LIMIT, CRUISE, ENGINE, GEAR, FUEL, ADBLUE, AIR_PRESSURE, COOLANT, OIL_PRESSURE, BATTERY,
            SIGNALS, BRAKES, WARNINGS, GAME_TIME, REST, JOB, EVENTS,
        )

        /** What [mode] shows until the driver chooses. */
        fun defaults(mode: ScreenMode): Set<TelemetryWidget> = if (mode == ScreenMode.DASHBOARD) DashboardDefaults else MapDefaults

        /** The two that are [REST]: a preference may still name either. */
        private val REST_KEYS = setOf("break", "sleep")

        /** Every widget named in [keys]; one that is not known is left out, so a damaged preference never breaks the app. */
        fun fromKeys(keys: String?): Set<TelemetryWidget> {
            val named = keys.orEmpty().split(',').map { if (it in REST_KEYS) REST.key else it }
            return entries.filter { it.key in named }.toSet()
        }

        fun toKeys(widgets: Set<TelemetryWidget>): String = entries.filter { it in widgets }.joinToString(",") { it.key }
    }
}

/** How large the map is drawn while it follows the truck, in percent: twice as much is twice as large. */
object MapZoom {
    const val DEFAULT = 100

    /** What can be chosen: from half to twice the size, with the default in the middle and each step about as large to the eye. */
    val Steps: List<Int> = listOf(50, 60, 70, 80, 90, DEFAULT, 120, 140, 160, 180, 200)

    /** What is not a step is the default, so a damaged preference never breaks the app. */
    fun fromStored(percent: Int): Int = percent.takeIf { it in Steps } ?: DEFAULT
}

/** How fast the directions are spoken, against how fast the device is set to speak. [key] is what is kept on disk. */
enum class SpeechRate(val key: String, val factor: Float) {
    SLOW("slow", 0.8f),
    NORMAL("normal", 1f),
    FAST("fast", 1.3f),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): SpeechRate = entries.firstOrNull { it.key == key } ?: NORMAL
    }
}

/** How the directions are spoken. */
data class VoiceSettings(
    val on: Boolean = false,
    /** The package of the speech engine, or null for the device's own choice. */
    val engine: String? = null,
    /** The engine's name for its voice, or null for the engine's own choice. */
    val voice: String? = null,
    val rate: SpeechRate = SpeechRate.NORMAL,
) {
    /** The same with another engine, which does not have the voices of the last one. */
    fun withEngine(engine: String?): VoiceSettings = copy(engine = engine, voice = null)
}

/** What the driver chose on this device. */
data class AppSettings(
    val theme: ThemeMode = ThemeMode.SYSTEM,
    /** The screen stays on while the app is open: a tablet on the dash must not go dark. */
    val keepScreenOn: Boolean = true,
    /** While following the truck the map turns with it, as a navigation app does. */
    val headingUp: Boolean = true,
    val language: AppLanguage = AppLanguage.SYSTEM,
    /** The dashed secret roads (roads the game keeps off its normal map view) are drawn on the map. */
    val showSecretRoads: Boolean = true,
    /** Traffic lights are marked on the map, and the distance to the next one on the route is shown. */
    val showTrafficLights: Boolean = true,
    /** Speed cameras are marked on the map. */
    val showSpeedCameras: Boolean = true,
    /** A map that was built without the heights has no slopes to shade, whatever is chosen, and one without the colors for height has one color. */
    val mapType: MapType = MapType.TERRAIN,
    val layout: MapLayout = MapLayout.DIGITAL,
    /** What the map shows, and what the dashboard does: each has its own, as they have not the same room. */
    val mapWidgets: Set<TelemetryWidget> = TelemetryWidget.MapDefaults,
    val dashboardWidgets: Set<TelemetryWidget> = TelemetryWidget.DashboardDefaults,
    val screenMode: ScreenMode = ScreenMode.MAP,
    val dashboardStyle: DashboardStyle = DashboardStyle.MODERN,
    val units: UnitsChoice = UnitsChoice.GAME,
    /** One of [MapZoom.Steps], on the map and the dashboard alike. */
    val mapZoom: Int = MapZoom.DEFAULT,
    /** What the button box shows, in this order, on the map and the dashboard alike. */
    val buttonBox: List<BoxButton> = BoxButton.Defaults,
    val voice: VoiceSettings = VoiceSettings(),
    /** A newer version of the app is looked for on GitHub. */
    val checkForUpdates: Boolean = true,
) {
    val drivingView: DrivingView
        get() = DrivingView.entries.first { if (screenMode == ScreenMode.DASHBOARD) it.style == dashboardStyle else it.layout == layout }

    /** The same settings with the driving screen as [view]; the look of the other mode stays as it was chosen. */
    fun withDrivingView(view: DrivingView): AppSettings =
        copy(screenMode = view.mode, layout = view.layout ?: layout, dashboardStyle = view.style ?: dashboardStyle)

    /** What the screen as it is now shows. */
    val widgets: Set<TelemetryWidget> get() = widgetsOf(screenMode)

    /** What the screen shows in this [mode]. */
    fun widgetsOf(mode: ScreenMode): Set<TelemetryWidget> = if (mode == ScreenMode.DASHBOARD) dashboardWidgets else mapWidgets

    /** The same settings with [widgets] shown on the screen as it is now; the other one keeps its own. */
    fun withWidgets(widgets: Set<TelemetryWidget>): AppSettings =
        if (screenMode == ScreenMode.DASHBOARD) copy(dashboardWidgets = widgets) else copy(mapWidgets = widgets)
}
