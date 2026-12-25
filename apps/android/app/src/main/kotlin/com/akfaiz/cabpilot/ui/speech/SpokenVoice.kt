package com.akfaiz.cabpilot.ui.speech

import java.util.Locale
import java.util.MissingResourceException

/** A voice of a speech engine, as far as choosing one needs it. [offline] is one that is on the device and speaks without the internet. */
internal data class SpokenVoice(val name: String, val locale: Locale, val offline: Boolean) {
    /** The two letters of its country, or none. Some engines name it by three. */
    val country: String
        get() = locale.country.let { code -> Locale.getISOCountries().firstOrNull { it.length == 2 && iso3 { Locale.Builder().setRegion(it).build().isO3Country } == code } ?: code }
}

/** Those of [all] that speak [language] and need no internet: the ones of its own country first, each country's together. */
internal fun voicesFor(language: Locale, all: List<SpokenVoice>): List<SpokenVoice> {
    val wanted = iso3 { language.isO3Language } ?: return emptyList()
    return all.filter { it.offline && iso3 { it.locale.isO3Language } == wanted }
        .sortedWith(compareBy({ it.country != language.country }, { it.country }, { it.name }))
}

/** Which of its country's voices it is among [voices], from 1: engines name their voices by codes that say nothing to a driver. */
internal fun SpokenVoice.numberIn(voices: List<SpokenVoice>): Int = voices.filter { it.country == country }.indexOf(this) + 1

/** The code in three letters, which is the same for engines that write two and those that write three; null for one that has none. */
private inline fun iso3(code: () -> String): String? = try {
    code()
} catch (_: MissingResourceException) {
    null
}
