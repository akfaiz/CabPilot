package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameMaps
import com.akfaiz.cabpilot.core.domain.mapsByGame
import kotlin.test.Test
import kotlin.test.assertEquals

class MapsByGameTest {
    private fun group(vararg maps: Pair<String, String?>) = mapsByGame(maps.toList()) { it.second }
        .map { GameMaps(it.game, it.maps.map { map -> map.first }) }

    @Test
    fun eachGameHasItsOwnListInAFixedOrderAndKeepsTheOrderOfItsMaps() {
        assertEquals(
            listOf(GameMaps(GameKind.ETS2, listOf("b", "d")), GameMaps(GameKind.ATS, listOf("a", "c"))),
            group("a" to "ats", "b" to "ets2", "c" to "ats", "d" to "ets2"),
        )
    }

    @Test
    fun mapsOfNoKnownGameComeLast() {
        assertEquals(
            listOf(GameMaps(GameKind.ATS, listOf("c")), GameMaps(GameKind.UNKNOWN, listOf("a", "b"))),
            group("a" to null, "b" to "other", "c" to "ats"),
        )
    }

    @Test
    fun aGameWithoutMapsIsLeftOut() {
        assertEquals(emptyList(), group())
        assertEquals(listOf(GameMaps(GameKind.ETS2, listOf("a"))), group("a" to "ets2"))
    }
}
