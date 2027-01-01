package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.MapList
import com.akfaiz.cabpilot.core.domain.MapStanding
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.RunningMap
import com.akfaiz.cabpilot.core.domain.mapStandings
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class MapStandingTest {
    private val alex = ProfileRef("416C6578", "Alex")
    private val finn = ProfileRef("46696E6E", "Finn")

    private fun saved(tag: Int, source: String = "mods-a", profile: ProfileRef = alex, game: String = "ets2") = LocalMap(
        manifestFor(byteArrayOf(tag.toByte())).copy(mapId = "blake3:$tag", sourceMapId = source, profile = profile, game = game), File("$tag"), 0,
    )

    private fun LocalMap.onPc(builtMs: Long? = 1, outdated: Boolean? = false): AvailableMap =
        MapFixtures.available(manifest).copy(builtMs = builtMs, outdated = outdated)

    private fun standing(map: LocalMap, offered: List<AvailableMap>, running: RunningMap? = null, others: List<LocalMap> = emptyList()) =
        mapStandings(listOf(map) + others, offered, running)[map.manifest.sha256]

    @Test
    fun nothingIsSaidAgainstTheMapThePcHasOrWhenItHasNone() {
        val map = saved(1)
        assertNull(standing(map, listOf(map.onPc())))
        assertNull(standing(map, emptyList()))
    }

    @Test
    fun aMapBuiltAgainIsTheUpdateOfTheOldOneWithTheSameModsOrWithOthers() {
        for (source in listOf("mods-a", "mods-b")) {
            val newer = saved(2, source).onPc()
            assertEquals(MapStanding.Newer(newer), standing(saved(1), listOf(newer)))
        }
    }

    @Test
    fun onlyAMapOfTheSameProfileGameAndModuleIsAnUpdate() {
        val other = listOf(
            saved(2, profile = finn).onPc(), saved(3, game = "ats").onPc(), saved(4).onPc().copy(module = "elsewhere"),
        )
        assertNull(standing(saved(1), other))
    }

    @Test
    fun ofSeveralTheNewestBuildIsTheUpdate() {
        val map = saved(1, "mods-a")
        val newest = saved(3, "mods-c").onPc(builtMs = 30)
        assertEquals(MapStanding.Newer(newest), standing(map, listOf(saved(2, "mods-b").onPc(builtMs = 20), newest, map.onPc(builtMs = 10))))
        assertNull(standing(map, listOf(map.onPc(builtMs = 40), newest)))
    }

    @Test
    fun anOlderPcThatNamesNoTimeIsBelievedOnlyWhenItHasOneMap() {
        val map = saved(1)
        val newer = saved(2, "mods-b").onPc(builtMs = null, outdated = null)
        assertEquals(MapStanding.Newer(newer), standing(map, listOf(newer)))
        assertNull(standing(map, listOf(newer, map.onPc(builtMs = null, outdated = null))))
    }

    @Test
    fun whileTheGameRunsOnlyAMapOfItsModsCounts() {
        val map = saved(1, "mods-a")
        val newest = saved(2, "mods-b").onPc(builtMs = 20)
        val offered = listOf(map.onPc(builtMs = 10), newest)
        val running = RunningMap(GameKind.ETS2, alex.id, "mods-a")
        assertNull(standing(map, offered, running), "the newest would hide the truck")
        assertNull(standing(map, offered, running.copy(profileId = finn.id)), "the same mods under another profile draw it too")
        assertEquals(MapStanding.Newer(newest), standing(map, offered, running.copy(sourceMapId = "mods-b")))
        assertNull(standing(map, offered, running.copy(sourceMapId = "mods-c")), "neither fits what runs")
        // Another game or profile, or a game that has not said, tells nothing about this map.
        for (other in listOf(running.copy(game = GameKind.ATS), running.copy(profileId = finn.id, sourceMapId = "mods-z"), running.copy(sourceMapId = null))) {
            assertEquals(MapStanding.Newer(newest), standing(map, offered, other))
        }
    }

    @Test
    fun aNewerBuildThatIsSavedAlreadyIsNotOfferedAgain() {
        val newer = saved(2, "mods-b")
        assertNull(standing(saved(1), listOf(newer.onPc()), others = listOf(newer)))
    }

    @Test
    fun aMapThePcWouldBuildOtherwiseNowIsOutdatedUntilItHasABetterOne() {
        val map = saved(1)
        assertEquals(MapStanding.Outdated, standing(map, listOf(map.onPc(outdated = true))))
        assertNull(standing(map, listOf(map.onPc(outdated = null))))
        val newer = saved(2).onPc(builtMs = 2)
        assertEquals(MapStanding.Newer(newer), standing(map, listOf(newer)))
    }

    @Test
    fun theListIsReadWithAndWithoutWhatOnlyANewerPcSays() {
        val old = """{"mapId":"m","schemaVersion":1,"sourceMapId":"s","profile":{"id":"a","name":"A"},"game":"ets2","module":"europe","packageSize":1,"sha256":"x"}"""
        val new = old.dropLast(1) + ""","builtMs":1735689600000,"outdated":true}"""
        val maps = ProtocolJson.decodeFromString(MapList.serializer(), """{"maps":[$old,$new]}""").maps
        assertEquals(listOf(null, 1735689600000), maps.map { it.builtMs })
        assertEquals(listOf(null, true), maps.map { it.outdated })
    }
}
