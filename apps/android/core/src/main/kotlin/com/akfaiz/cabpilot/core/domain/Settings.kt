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

/** How the dashboard looks. [key] is what is kept on disk. */
enum class DashboardStyle(val key: String) {
    DIGITAL("digital"),
    RETRO("retro"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): DashboardStyle = entries.firstOrNull { it.key == key } ?: DIGITAL
    }
}

/**
 * How the readings look on the map: as large figures, as small ones among smaller cards and buttons, or as dials with
 * needles. [key] is what is kept on disk.
 */
enum class MapLayout(val key: String) {
    DIGITAL("digital"),
    MINIMALIST("minimalist"),
    CLASSIC("classic"),
    ;

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): MapLayout = entries.firstOrNull { it.key == key } ?: DIGITAL
    }
}

/** One thing the truck tells that is drawn on the map, and that the driver can hide. [key] is what is kept on disk. */
enum class TelemetryWidget(val key: String) {
    SPEED("speed"),
    SPEED_LIMIT("speed_limit"),
    ENGINE("engine"),
    GEAR("gear"),
    /** The tank, and the card that says it is low. */
    FUEL("fuel"),
    /** The time left to the next mandatory break. */
    BREAK("break"),
    /** The time left until the driver has to sleep. */
    SLEEP("sleep"),
    /** The clock of the game, at the top of the map. */
    GAME_TIME("game_time"),
    /** The speed the cruise control holds, by the speed. */
    CRUISE("cruise"),
    /** The dashboard's lamps that are lit. */
    WARNINGS("warnings"),
    DAMAGE("damage"),
    JOB("job"),
    /** A word when a fine, a toll or a delivery happens. */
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

        /** Every widget named in [keys]; one that is not known is left out, so a damaged preference never breaks the app. */
        fun fromKeys(keys: String?): Set<TelemetryWidget> = keys.orEmpty().split(',').let { named -> entries.filter { it.key in named }.toSet() }

        fun toKeys(widgets: Set<TelemetryWidget>): String = entries.filter { it in widgets }.joinToString(",") { it.key }
    }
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
    val layout: MapLayout = MapLayout.DIGITAL,
    /** Kept as what is hidden, so a widget that is new to the app shows until it is hidden too. */
    val hiddenWidgets: Set<TelemetryWidget> = emptySet(),
    val screenMode: ScreenMode = ScreenMode.MAP,
    val dashboardStyle: DashboardStyle = DashboardStyle.DIGITAL,
    val units: UnitsChoice = UnitsChoice.GAME,
)
