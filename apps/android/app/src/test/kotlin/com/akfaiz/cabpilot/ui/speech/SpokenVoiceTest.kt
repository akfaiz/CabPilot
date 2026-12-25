package com.akfaiz.cabpilot.ui.speech

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

/** Which voices of an engine the driver can choose from, and what they are called by. */
class SpokenVoiceTest {
    private fun voice(name: String, tag: String, offline: Boolean = true) = SpokenVoice(name, Locale.forLanguageTag(tag), offline)

    @Test
    fun only_voices_of_the_language_that_need_no_internet_can_be_chosen() {
        val all = listOf(voice("b", "id-ID"), voice("net", "id-ID", offline = false), voice("a", "id-ID"), voice("de", "de-DE"))
        assertEquals(listOf("a", "b"), voicesFor(Locale.forLanguageTag("id"), all).map { it.name })
        assertEquals(emptyList<SpokenVoice>(), voicesFor(Locale.ENGLISH, all))
    }

    @Test
    fun an_engine_can_name_languages_and_countries_by_two_letters_or_three_and_indonesian_by_its_old_code() {
        val all = listOf(voice("old", "in-ID"), SpokenVoice("three", Locale("ind", "IDN"), offline = true))
        val found = voicesFor(Locale.forLanguageTag("id-ID"), all)
        assertEquals(listOf("old", "three"), found.map { it.name })
        assertEquals(listOf("ID", "ID"), found.map { it.country })
    }

    @Test
    fun a_language_no_one_knows_does_no_harm() {
        assertEquals(emptyList<SpokenVoice>(), voicesFor(Locale.ENGLISH, listOf(voice("odd", "xx-XX"))))
        assertEquals("a voice without a country", "", voice("plain", "en").country)
    }

    @Test
    fun the_countrys_own_voices_come_first_and_each_country_counts_its_own() {
        val all = listOf(voice("us2", "en-US"), voice("au1", "en-AU"), voice("gb1", "en-GB"), voice("us1", "en-US"))
        val found = voicesFor(Locale.UK, all)
        assertEquals(listOf("gb1", "au1", "us1", "us2"), found.map { it.name })
        assertEquals(listOf(1, 1, 1, 2), found.map { it.numberIn(found) })
    }
}
