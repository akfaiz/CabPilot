package com.akfaiz.cabpilot.core.domain

/**
 * The saved map to open for what the game is running, or null if none of them fits. [saved] is in the library's
 * order (most recently opened first), so of equally good maps that one wins.
 *
 * A map is built for a profile, and the PC says which profile and which map inputs are running, so, best first:
 *
 * 1. the map for this profile and these exact inputs: it draws the truck;
 * 2. a map of these exact inputs built under another profile's name (same mods): it draws the truck too;
 * 3. the map built for this profile, whose inputs have since changed: it opens but will say that it does not
 *    match, which tells the player that the PC needs to build it again.
 *
 * Only the same game is ever chosen.
 */
fun chooseSavedMap(saved: List<LocalMap>, snapshot: TelemetrySnapshot?): LocalMap? {
    if (snapshot == null) return null
    val source = snapshot.sourceMapId
    val profile = snapshot.profile?.id
    if (source == null && profile == null) return null
    val sameGame = saved.filter { it.manifest.game == snapshot.game.wire }
    fun forProfile(map: LocalMap) = profile != null && map.manifest.profile.id == profile
    fun forSource(map: LocalMap) = source != null && map.manifest.sourceMapId == source
    return sameGame.firstOrNull { forProfile(it) && forSource(it) }
        ?: sameGame.firstOrNull { forSource(it) }
        ?: sameGame.firstOrNull { forProfile(it) }
}
