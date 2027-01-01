package com.akfaiz.cabpilot.core.domain

/** What the PC's list of maps says against a saved map. */
sealed interface MapStanding {
    /** The PC has a newer build for the same profile, [map], which can be downloaded in its place. */
    data class Newer(val map: AvailableMap) : MapStanding

    /** The PC has nothing better yet, but says that the map has to be built again. */
    data object Outdated : MapStanding
}

/** What the game runs, as far as it decides which map belongs to it. */
data class RunningMap(val game: GameKind, val profileId: String?, val sourceMapId: String?)

/**
 * The saved maps, by digest, that something is to be said against, given what the PC offers ([offered]).
 *
 * A profile's map is the newest the PC has for it. The PC keeps one for each set of mods the profile was built with,
 * so while the game tells which one is [running], only a map of that set counts: another would hide the truck. A newer
 * build that is saved here already is not offered again.
 */
fun mapStandings(saved: List<LocalMap>, offered: List<AvailableMap>, running: RunningMap?): Map<String, MapStanding> {
    val here = saved.map { it.manifest.sha256 }.toSet()
    return buildMap {
        for (map in saved.map { it.manifest }) {
            val best = newestFor(map, offered, running) ?: continue
            if (best.sha256 !in here) put(map.sha256, MapStanding.Newer(best))
            else if (best.sha256 == map.sha256 && best.outdated == true) put(map.sha256, MapStanding.Outdated)
        }
    }
}

private fun newestFor(map: VectorManifest, offered: List<AvailableMap>, running: RunningMap?): AvailableMap? {
    val source = running?.takeIf { it.game.wire == map.game && (it.profileId == map.profile.id || it.sourceMapId == map.sourceMapId) }?.sourceMapId
    val candidates = offered.filter {
        it.game == map.game && it.module == map.module && it.profile.id == map.profile.id && (source == null || it.sourceMapId == source)
    }
    // An older PC does not say when a map was built: of several it is then not known which is the newest.
    return candidates.singleOrNull() ?: candidates.takeIf { all -> all.all { it.builtMs != null } }?.maxByOrNull { it.builtMs ?: 0 }
}
