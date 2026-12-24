package com.akfaiz.cabpilot.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.ui.theme.StatusColors

/** What to tell the driver about the connection, in words first, with a color as a second signal. */
@Composable
fun statusLabel(live: LiveState): Pair<String, Color> {
    val (id, color) = statusWords(live)
    return stringResource(id) to color
}

@Composable
private fun statusWords(live: LiveState): Pair<Int, Color> = if (live.networkBlocked) R.string.status_no_permission to StatusColors.problem else when (live.link) {
    LinkState.NEEDS_REPAIR -> R.string.status_removed to StatusColors.problem
    LinkState.IDENTITY_CHANGED -> R.string.status_identity_changed to StatusColors.problem
    LinkState.CONNECTING -> R.string.status_connecting to StatusColors.offline
    LinkState.WAITING_TO_RETRY -> (if (live.connection.pcBusy) R.string.status_pc_busy else R.string.status_retrying) to StatusColors.stale
    LinkState.CONNECTED -> when (live.freshness) {
        Freshness.LIVE -> when (live.snapshot?.gameStatus) {
            GameStatus.PAUSED -> R.string.status_paused to StatusColors.stale
            else -> R.string.status_live to StatusColors.live
        }
        Freshness.STALE -> R.string.status_stale to StatusColors.stale
        Freshness.OFFLINE -> R.string.status_waiting_game to StatusColors.offline
    }
}
