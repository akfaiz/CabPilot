package com.akfaiz.cabpilot.core.domain

/** What the driver reads: kilometres and litres, or US miles and gallons. */
enum class UnitSystem { METRIC, IMPERIAL }

/** The units the driver asked for. [key] is what is kept on disk. */
enum class UnitsChoice(val key: String) {
    /** As the running game has them: American Truck Simulator is in miles. */
    GAME("game"),
    METRIC("metric"),
    IMPERIAL("imperial"),
    ;

    fun unitsFor(game: GameKind): UnitSystem = when (this) {
        METRIC -> UnitSystem.METRIC
        IMPERIAL -> UnitSystem.IMPERIAL
        GAME -> if (game == GameKind.ATS) UnitSystem.IMPERIAL else UnitSystem.METRIC
    }

    companion object {
        /** An unknown or missing key means the default, so a damaged preference never breaks the app. */
        fun fromKey(key: String?): UnitsChoice = entries.firstOrNull { it.key == key } ?: GAME
    }
}
