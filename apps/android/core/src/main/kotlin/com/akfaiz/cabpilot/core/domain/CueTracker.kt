package com.akfaiz.cabpilot.core.domain

/**
 * Tells the announcements made on this connection from those made before it, by the rules of
 * docs/protocol/lan-api-v1.md: what the first snapshot of a connection carries was said before, and the numbers of the
 * PC start over when it restarts. The ones handed on are numbered anew, so that a later one always has the greater
 * number, over all connections.
 *
 * Not thread safe; call from one coroutine or synchronize outside.
 */
internal class CueTracker {
    /** The greatest number handed on. */
    private var greatest = 0L

    /** The greatest number the PC had used when the connection began; null until its first snapshot. */
    private var before: Long? = null

    /** What to add to a number of the PC on this connection. */
    private var offset = 0L

    fun beginConnection() {
        before = null
    }

    /** Of [cues], those in the newest snapshot, the ones made on this connection. */
    fun accept(cues: List<Cue>): List<Cue> {
        val known = before ?: (cues.maxOfOrNull { it.sequence } ?: 0L).also {
            before = it
            offset = greatest - it
        }
        val made = cues.filter { it.sequence > known }.map { it.copy(sequence = it.sequence + offset) }
        greatest = maxOf(greatest, made.maxOfOrNull { it.sequence } ?: 0L)
        return made
    }
}
