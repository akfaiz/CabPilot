package com.akfaiz.cabpilot.ui.map

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import com.akfaiz.cabpilot.connection.CheckpointsAnswer
import com.akfaiz.cabpilot.connection.StopsAnswer
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.components.RestTimes
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What stands at the side of the screen: the search for a place, or the buttons of the game. */
internal enum class SidePanel { SEARCH, BUTTONS }

/** What a small card can be open about: the fuel, a time left to a rest, the lamps, the damage, the job or the stops. */
internal enum class MapDetail(val rest: RestTimes?) {
    FUEL(null),
    BREAK(RestTimes.BREAK),
    SLEEP(RestTimes.SLEEP),
    BOTH(RestTimes.BOTH),
    WARNINGS(null),
    DAMAGE(null),
    JOB(null),
    STOPS(null),
    ;

    companion object {
        fun of(times: RestTimes): MapDetail = entries.first { it.rest == times }
    }
}

/** What the person has done with the map screen: how the map is looked at, the place looked at, and what is open over it. */
@Stable
internal class MapScreenState(
    following: MutableState<Boolean>,
    headingUp: MutableState<Boolean>,
    detail: MutableState<MapDetail?>,
    side: MutableState<SidePanel?>,
) {
    var following by following
    var headingUp by headingUp

    /** The reading or time left that was pressed, while its details are open. */
    var detail by detail

    /** Of the two panels one is open at a time. */
    var side by side

    var problem by mutableStateOf<UiText?>(null)

    /** Why the last look for a stop found nothing. It goes with the next thing looked at or searched for. */
    var stopProblem by mutableStateOf<UiText?>(null)

    /** What came of asking for the checkpoints of the game. The search panel says it while it is open, else a banner, for a while. */
    var checkpoints by mutableStateOf<CheckpointsAnswer?>(null)

    /** Counts the compass presses that only turn the map back to north. */
    var northRequest by mutableIntStateOf(0)

    /** The camera's bearing, for the compass. Only the compass reads it, while drawing. */
    var bearing by mutableFloatStateOf(0f)

    /** A flat map turned by hand: the compass straightens it before it changes anything else. */
    val turnedByHand by derivedStateOf { !this.following && !this.headingUp && !Display.isNorth(bearing) }

    /** The place being looked at before leading to it: the pin, the popup over it, and the places a step away. */
    var preview by mutableStateOf<PlacePreview?>(null)
        private set

    /** Grows each time the camera is to fly to [preview]. */
    var focusTick by mutableIntStateOf(0)
        private set
    var pinOnScreen by mutableStateOf<Offset?>(null)
    var lookingUp by mutableStateOf(false)
        private set

    /** Looks at a place, and flies the camera there; one that is not on this map is not shown. */
    fun show(next: PlacePreview?, manifest: VectorManifest) {
        if (next != null && manifest.projection.toLonLat(next.current.x, next.current.z) == null) return
        preview = next
        if (next != null) {
            detail = null
            stopProblem = null
            focusTick++
            following = false
        }
    }

    /** More is known of the place looked at, which stays the same. */
    fun tell(more: (PlacePreview) -> PlacePreview) {
        preview = preview?.let(more)
    }

    /** The room around the pin has changed: the camera places it anew. */
    fun placeAgain() {
        if (preview != null) focusTick++
    }

    /** Looks at the place no longer. The [dashboard]'s map is there for the truck, so it goes back to it. */
    fun putDown(dashboard: Boolean) {
        if (dashboard && preview != null) following = true
        preview = null
    }

    /** The place looked at was chosen to drive to: back to the truck. */
    fun chosen() {
        preview = null
        if (side == SidePanel.SEARCH) side = null
        following = true
    }

    /** Opens the details of [pressed]; a second press on the same thing closes what the first opened. */
    fun open(pressed: MapDetail, room: MapRoom) {
        detail = pressed.takeIf { it != detail }
        // The dashboard's map has room for one card over it.
        if (room.dashboard) {
            putDown(dashboard = true)
            if (!room.panelStays && side == SidePanel.SEARCH) side = null
        }
    }

    /** The nearest stops of a kind, one at a time; a second press waits for the first answer. */
    fun lookUp(kind: StopKind, manifest: VectorManifest, scope: CoroutineScope, find: suspend (StopKind) -> StopsAnswer) {
        if (lookingUp) return
        lookingUp = true
        stopProblem = null
        scope.launch {
            when (val answer = find(kind)) {
                is StopsAnswer.Found -> show(answer.preview, manifest)
                is StopsAnswer.Problem -> stopProblem = answer.words
            }
            lookingUp = false
        }
    }

    /**
     * Leads by the checkpoints of the in-game map. The panel goes when all were taken; else it has something to say. Where the
     * [banner] would have no room, the panel says that too, and goes when it can have been read.
     */
    fun byCheckpoints(scope: CoroutineScope, banner: Boolean, ask: suspend () -> CheckpointsAnswer) {
        if (lookingUp) return
        lookingUp = true
        stopProblem = null
        checkpoints = null
        scope.launch {
            val answer = ask()
            val all = answer is CheckpointsAnswer.Led && answer.all
            if (all && banner) chosen()
            checkpoints = answer
            lookingUp = false
            if (all && !banner) {
                delay(READ_MS)
                if (checkpoints === answer && side == SidePanel.SEARCH) {
                    checkpoints = null
                    chosen()
                }
            }
        }
    }
}

/** How long the panel stands to have its last words read. */
private const val READ_MS = 4_000L

/** What is open and how the map is looked at outlives a rotation; the rest starts anew. */
@Composable
internal fun rememberMapScreenState(headingUpByDefault: Boolean): MapScreenState {
    val following = rememberSaveable { mutableStateOf(true) }
    val headingUp = rememberSaveable(headingUpByDefault) { mutableStateOf(headingUpByDefault) }
    val detail = rememberSaveable { mutableStateOf<MapDetail?>(null) }
    val side = rememberSaveable { mutableStateOf<SidePanel?>(null) }
    return remember(headingUp) { MapScreenState(following, headingUp, detail, side) }
}
