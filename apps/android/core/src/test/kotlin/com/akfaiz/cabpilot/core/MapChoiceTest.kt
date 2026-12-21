package com.akfaiz.cabpilot.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.Position
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.domain.chooseSavedMap

class MapChoiceTest {
    private val alex = ProfileRef("416C6578", "Alex")
    private val finn = ProfileRef("46696E6E", "Finn")

    private fun saved(tag: String, source: String, profile: ProfileRef, game: String = "ets2"): LocalMap {
        val manifest = manifestFor(ByteArray(8) { tag.hashCode().toByte() })
            .copy(mapId = "blake3:$tag", game = game, sourceMapId = source, profile = profile)
        return LocalMap(manifest, File(tag), 0)
    }

    private fun snapshot(source: String?, profile: ProfileRef?, game: GameKind = GameKind.ETS2) = TelemetrySnapshot(
        1, "s", 1, 0, GameStatus.DRIVING, game, Vehicle(), Position(0.0, 0.0, 0.0, 0.0, 0.0, 0.0), Navigation(),
        sourceMapId = source, profile = profile,
    )

    @Test
    fun theMapOfTheRunningProfileAndMapInputsWins() {
        val library = listOf(
            saved("other-profile-same-mods", "mods-a", finn),
            saved("this-profile-old-mods", "mods-old", alex),
            saved("this-profile", "mods-a", alex),
        )
        assertEquals("this-profile", chooseSavedMap(library, snapshot("mods-a", alex))?.file?.name)
    }

    @Test
    fun theSameModsUnderAnotherProfileStillDrawTheTruck() {
        val library = listOf(saved("finn-map", "mods-a", finn), saved("zo-map", "mods-a", ProfileRef("5A6F", "Zo")))
        // Equally good maps: the library's order (most recently opened first) decides.
        assertEquals("finn-map", chooseSavedMap(library, snapshot("mods-a", alex))?.file?.name)
        assertEquals("zo-map", chooseSavedMap(library.reversed(), snapshot("mods-a", null))?.file?.name)
    }

    @Test
    fun aProfilesMapWhoseModsChangedIsOpenedSoThePlayerSeesItIsOutOfDate() {
        val library = listOf(saved("finn", "mods-b", finn), saved("alex-old", "mods-old", alex))
        assertEquals("alex-old", chooseSavedMap(library, snapshot("mods-new", alex))?.file?.name)
        // Without the PC's map identity the profile alone picks the map.
        assertEquals("alex-old", chooseSavedMap(library, snapshot(null, alex))?.file?.name)
    }

    @Test
    fun nothingIsChosenWithoutAnIdentityOrForAnotherGameOrWhenNothingFits() {
        val library = listOf(saved("alex", "mods-a", alex))
        assertNull(chooseSavedMap(library, null))
        assertNull(chooseSavedMap(library, snapshot(null, null)))
        assertNull(chooseSavedMap(library, snapshot("mods-a", alex, GameKind.ATS)))
        assertNull(chooseSavedMap(library, snapshot("mods-z", finn)))
        assertNull(chooseSavedMap(emptyList(), snapshot("mods-a", alex)))
        assertNull(chooseSavedMap(listOf(saved("a", "mods-a", alex, game = "ats")), snapshot("mods-a", alex)))
    }
}
