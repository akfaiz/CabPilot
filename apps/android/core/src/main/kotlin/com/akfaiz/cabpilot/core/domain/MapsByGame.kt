package com.akfaiz.cabpilot.core.domain

/** The maps of one game; [GameKind.UNKNOWN] holds those of a game this app does not know. */
data class GameMaps<T>(val game: GameKind, val maps: List<T>)

/**
 * [maps] apart by game, in the order of [GameKind] so that a game keeps its place in the list. Within a game the order
 * is kept, and a game without maps is left out. [game] is the word the package names its game with, if it names one.
 */
fun <T> mapsByGame(maps: List<T>, game: (T) -> String?): List<GameMaps<T>> {
    val groups = maps.groupBy { map -> GameKind.entries.firstOrNull { it.wire == game(map) } ?: GameKind.UNKNOWN }
    return GameKind.entries.mapNotNull { kind -> groups[kind]?.let { GameMaps(kind, it) } }
}
