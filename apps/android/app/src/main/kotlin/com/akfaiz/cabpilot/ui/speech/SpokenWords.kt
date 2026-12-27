package com.akfaiz.cabpilot.ui.speech

import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppLanguage
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.ui.components.laneChoiceWords
import java.util.Locale

/**
 * The words of one announcement. [string] turns a string resource and its arguments into text in the language
 * the voice will speak (and [inMeters] puts a distance in front, a plural in some languages), so the choice of phrase is here, where it can be tested, and the phrases are in
 * `strings.xml`, where they can be translated whole: a language may order the words its own way.
 */
internal fun spokenWords(
    cue: Cue,
    string: (id: Int, args: List<Any>) -> String,
    inMeters: (meters: Int, what: String) -> String,
): String {
    if (cue.leaveNow) return string(R.string.speak_leave_now, emptyList())
    val turn = turnWords(cue.turn, cue.exit, arrival = if (cue.inMeters == null) R.string.speak_arriving else R.string.speak_arrive, string)
    val what = cue.then?.let { string(R.string.speak_then, listOf(turn, turnWords(it.turn, it.exit, R.string.speak_arrive, string))) } ?: turn
    val whole = cue.lanes?.let { laneChoiceWords(it, string) }?.let { string(R.string.speak_with_lanes, listOf(what, it)) } ?: what
    val meters = cue.inMeters ?: return whole
    return inMeters(meters, whole)
}

private fun turnWords(turn: Turn, exit: Int, arrival: Int, string: (id: Int, args: List<Any>) -> String): String =
    when (turn) {
        Turn.ARRIVE -> string(arrival, emptyList())
        Turn.UNKNOWN -> string(R.string.speak_unknown, emptyList())
        Turn.LEFT -> string(R.string.speak_left, emptyList())
        Turn.RIGHT -> string(R.string.speak_right, emptyList())
        Turn.SLIGHT_LEFT -> string(R.string.speak_slight_left, emptyList())
        Turn.SLIGHT_RIGHT -> string(R.string.speak_slight_right, emptyList())
        Turn.SHARP_LEFT -> string(R.string.speak_sharp_left, emptyList())
        Turn.SHARP_RIGHT -> string(R.string.speak_sharp_right, emptyList())
        Turn.UTURN -> string(R.string.speak_uturn, emptyList())
        Turn.FERRY -> string(R.string.speak_ferry, emptyList())
        Turn.TRAIN -> string(R.string.speak_train, emptyList())
        Turn.CROSSING -> string(R.string.speak_crossing, emptyList())
        Turn.KEEP_LEFT -> string(R.string.speak_keep_left, emptyList())
        Turn.KEEP_RIGHT -> string(R.string.speak_keep_right, emptyList())
        Turn.EXIT_LEFT -> string(R.string.speak_exit_left, emptyList())
        Turn.EXIT_RIGHT -> string(R.string.speak_exit_right, emptyList())
        Turn.STRAIGHT -> string(R.string.speak_straight, emptyList())
        Turn.ROUNDABOUT -> when (exit) {
            1 -> string(R.string.speak_roundabout_exit_1, emptyList())
            2 -> string(R.string.speak_roundabout_exit_2, emptyList())
            3 -> string(R.string.speak_roundabout_exit_3, emptyList())
            4 -> string(R.string.speak_roundabout_exit_4, emptyList())
            5 -> string(R.string.speak_roundabout_exit_5, emptyList())
            in 6..Int.MAX_VALUE -> string(R.string.speak_roundabout_exit_n, listOf(exit))
            else -> string(R.string.speak_roundabout, emptyList())
        }
    }

/** The language to speak on a device set to [wanted]: that one when the phrases are translated to it, else English, which they then are in. */
internal fun spokenLanguage(wanted: Locale): Locale {
    // Compared as locales, not tags: Android can call Indonesian "in" as well as "id".
    val translated = AppLanguage.entries.mapNotNull { it.tag }.any { Locale.forLanguageTag(it).language == wanted.language }
    return if (translated) wanted else Locale.ENGLISH
}
