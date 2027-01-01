package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.MapStanding
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.maps.MapsUiState
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind

/** What is to be said against the open map, and what can be done about it. */
class MapUpdate(
    /** The PC has a newer build of it. */
    internal val ready: Boolean,
    /** How far the download of a map is, 0 to 1; null while there is none. */
    internal val progress: Float?,
    internal val problem: UiText?,
    internal val onUpdate: () -> Unit,
    internal val onCancel: () -> Unit,
    /** Say no more of it. */
    internal val onLater: () -> Unit,
) {
    companion object {
        /** Null while there is nothing to say, or what there is was put off. */
        fun of(maps: MapsUiState, onUpdate: () -> Unit, onCancel: () -> Unit, onLater: () -> Unit): MapUpdate? {
            val standing = maps.standing
            if (maps.downloading == null && (standing == null || standing == maps.putOff)) return null
            return MapUpdate(standing is MapStanding.Newer, maps.progress.takeIf { maps.downloading != null }, maps.updateProblem, onUpdate, onCancel, onLater)
        }
    }
}

/** What to say of the [update] over the map, where the map can no longer be used with the game ([mismatch]) in place of saying that alone. */
@Composable
internal fun updateSaid(update: MapUpdate?, mismatch: Boolean): Said {
    val words = when {
        update == null -> null
        update.progress != null -> stringResource(R.string.maps_downloading, (update.progress * 100).toInt())
        update.problem != null -> update.problem.asString()
        update.ready -> stringResource(if (mismatch) R.string.map_notice_mismatch_newer else R.string.maps_newer)
        else -> stringResource(R.string.maps_outdated)
    }
    return Said(words, problem = update?.progress == null && update?.problem != null, lasting = true, action = update?.let { { UpdateActions(it) } })
}

/** The reason the truck is hidden is said with the update that brings it back, and not beside it. */
internal fun saysMismatch(notice: MapNotice, update: MapUpdate?): Boolean = notice == MapNotice.MISMATCH && update != null

@Composable
private fun UpdateActions(update: MapUpdate) {
    if (update.progress != null) {
        ActionButton(stringResource(R.string.maps_cancel_download), update.onCancel, kind = ActionKind.QUIET)
    } else {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (update.ready) ActionButton(stringResource(R.string.maps_update), update.onUpdate)
            ActionButton(stringResource(R.string.maps_update_later), update.onLater, kind = ActionKind.QUIET)
        }
    }
}
