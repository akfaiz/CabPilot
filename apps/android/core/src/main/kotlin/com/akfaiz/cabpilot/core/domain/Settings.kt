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

/** What the driver chose on this device. */
data class AppSettings(
    val theme: ThemeMode = ThemeMode.SYSTEM,
    /** The screen stays on while the app is open: a tablet on the dash must not go dark. */
    val keepScreenOn: Boolean = true,
    /** While following the truck the map turns with it, as a navigation app does. */
    val headingUp: Boolean = true,
)
