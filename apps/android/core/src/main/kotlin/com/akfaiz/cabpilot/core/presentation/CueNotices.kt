package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.Cue

/**
 * Tells which announcements are to be said now: each once. An announcement stays for as long as it holds, so those there
 * at the first look are from before, and not said late.
 */
class CueNotices {
    private var seen: Long? = null

    /** The new ones among [cues], oldest first. */
    fun see(cues: List<Cue>): List<Cue> {
        val last = cues.maxOfOrNull { it.sequence } ?: 0L
        val before = seen ?: last
        seen = maxOf(before, last)
        return cues.filter { it.sequence > before }.sortedBy { it.sequence }
    }
}
