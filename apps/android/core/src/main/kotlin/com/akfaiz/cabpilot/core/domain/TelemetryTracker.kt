package com.akfaiz.cabpilot.core.domain

/** How much the displayed numbers can be trusted right now. */
enum class Freshness {
    /** Frames are arriving. */
    LIVE,

    /** The game went quiet (or no frame for a moment). The last values are shown marked as old. */
    STALE,

    /** No game connected to the PC, or no data received yet. Nothing to show as current. */
    OFFLINE,
}

/**
 * Applies the stream rules of docs/protocol/lan-api-v1.md:
 *
 * * Staleness is decided on this device's own monotonic clock ([clockMs]), never by comparing the
 *   server's `timestampMs` with ours.
 * * A new `sessionId` starts a new session (game or plugin restarted).
 * * Within a session a `sequence` that goes backwards is dropped. The same sequence is accepted,
 *   because the PC repeats the last frame with `gameStatus = stale` when the game goes quiet.
 * * A new connection starts a new baseline ([beginConnection]): it may be a restarted server whose
 *   sequence counts from the start again, and frames must not stay dropped until it catches up.
 * * The truck is never extrapolated: after a gap the last real values stay, marked [Freshness.STALE].
 *
 * Not thread safe; call from one coroutine or synchronize outside.
 */
class TelemetryTracker(
    private val clockMs: () -> Long,
    private val staleAfterMs: Long = 1000,
) {
    private var latest: TelemetrySnapshot? = null
    private var arrivedAtMs: Long = 0
    private var baselineValid = false

    /** The newest accepted snapshot, or null before the first one. */
    val snapshot: TelemetrySnapshot? get() = latest

    /** Returns false when [next] was dropped as out of order. */
    fun accept(next: TelemetrySnapshot): Boolean {
        val current = latest
        if (baselineValid && current != null && current.sessionId == next.sessionId && next.sequence < current.sequence) return false
        baselineValid = true
        latest = next
        arrivedAtMs = clockMs()
        return true
    }

    /**
     * Call when a new stream starts. The last snapshot stays visible (marked stale by the clock)
     * until the first frame of the new connection arrives, which is accepted whatever its sequence.
     */
    fun beginConnection() {
        baselineValid = false
    }

    /** Forget everything, for example after pairing with a different server. */
    fun reset() {
        latest = null
        baselineValid = false
    }

    fun freshness(): Freshness {
        val current = latest ?: return Freshness.OFFLINE
        return when {
            current.gameStatus == GameStatus.DISCONNECTED -> Freshness.OFFLINE
            current.gameStatus == GameStatus.STALE -> Freshness.STALE
            clockMs() - arrivedAtMs > staleAfterMs -> Freshness.STALE
            else -> Freshness.LIVE
        }
    }
}
