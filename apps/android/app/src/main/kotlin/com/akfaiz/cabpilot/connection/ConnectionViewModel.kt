package com.akfaiz.cabpilot.connection

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.domain.ActiveLink
import com.akfaiz.cabpilot.core.domain.AddVia
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.presentation.PlacePreview
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.Freshness
import com.akfaiz.cabpilot.core.domain.HostPort
import com.akfaiz.cabpilot.core.domain.GameCheckpoints
import com.akfaiz.cabpilot.core.domain.LanApiFactory
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LiveConnection
import com.akfaiz.cabpilot.core.domain.MAX_VIAS
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.info
import com.akfaiz.cabpilot.core.domain.PairingLink
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText

/** The user is looking at a PC they have not paired with yet. */
data class PairingOffer(val link: PairingLink, val serverName: String)

/** The last search for a place: what was asked, and [places], null until the PC has answered. */
data class PlaceSearchState(
    val query: String = "",
    val searching: Boolean = false,
    val places: List<FoundPlace>? = null,
    val problem: UiText? = null,
)

/** What the PC said to a request for the stops of one kind. */
sealed interface CheckpointsAnswer {
    val words: UiText

    /** They are led to, [all] or some; [words] say how many, and how old the save is they are from. */
    data class Led(override val words: UiText, val all: Boolean) : CheckpointsAnswer

    data class Problem(override val words: UiText) : CheckpointsAnswer
}

sealed interface StopsAnswer {
    data class Found(val preview: PlacePreview) : StopsAnswer

    data class Problem(val words: UiText) : StopsAnswer
}

/** What the screens know of the live link: the connection itself, and why the last destination was refused. */
data class LiveState(
    val connection: LiveConnection = LiveConnection(),
    /** Why the PC did not take the last destination request; cleared by the next request. */
    val routeProblem: UiText? = null,
    /** Why the PC did not take the last navigation mode; cleared by the next request and by a route update. */
    val modeProblem: UiText? = null,
    val search: PlaceSearchState = PlaceSearchState(),
    /** Android does not let the app reach the PC: nothing is being tried until the person allows it. */
    val networkBlocked: Boolean = false,
) {
    val link: LinkState get() = connection.link
    val snapshot: TelemetrySnapshot? get() = connection.snapshot
    val freshness: Freshness get() = connection.freshness

    /** The CabPilot route the PC works out; null until the stream has sent it. */
    val route: RouteUpdate? get() = connection.route

    /** The turn announcements that hold now. */
    val cues: List<Cue> get() = connection.cues

    /** Not connected, and working on it. */
    val isTrying: Boolean get() = !networkBlocked && (link == LinkState.CONNECTING || link == LinkState.WAITING_TO_RETRY)

    /** The navigation mode of the PC; null while it cannot be asked for another, or knows none. */
    val navigationMode: NavigationMode? get() = route?.mode?.takeIf { link == LinkState.CONNECTED && !networkBlocked }

    /** Connected to the PC and the latest data is current: the only state in which a truck may be drawn. */
    val isFresh: Boolean get() = connection.isFresh
}

data class AppUiState(
    val loaded: Boolean = false,
    val paired: PairedInfo? = null,
    val offer: PairingOffer? = null,
    val busy: Boolean = false,
    /** A pairing link arrived from outside the app and waits for the network permission. */
    val hasIncomingLink: Boolean = false,
    /** A problem to show on the pairing screens. */
    val problem: UiText? = null,
    val live: LiveState = LiveState(),
)

/**
 * Pairing and the screens' view of the connection. The reconnect loop itself is [ConnectionManager]; this class
 * turns what it reports, and what goes wrong, into state and words for the UI.
 */
class ConnectionViewModel(
    private val session: PairedSession,
    private val lan: LanApiFactory,
    private val connections: ConnectionManager,
    /** What this device calls itself when it asks to pair. */
    private val deviceName: () -> String,
) : ViewModel() {
    private val _state = MutableStateFlow(AppUiState())
    val state: StateFlow<AppUiState> = _state.asStateFlow()

    // A link from another app holds a one-use secret: kept in memory only, never in saved state.
    private var incomingLink: String? = null

    private var searchJob: Job? = null

    /** Asking the PC to pair, which waits for a person there. */
    private var pairingJob: Job? = null

    private var networkAllowed = false

    init {
        _state.value = AppUiState(loaded = true, paired = session.server.value?.info())
        viewModelScope.launch {
            connections.state.collect { live -> _state.update { it.copy(live = it.live.copy(connection = live)) } }
        }
    }

    /**
     * Starts or stops the live connection. The screen calls this when it knows the local network
     * permission state, because Android 17 blocks LAN traffic without it.
     */
    fun setLocalNetworkAllowed(allowed: Boolean) {
        networkAllowed = allowed
        _state.update { it.copy(live = it.live.copy(networkBlocked = !allowed)) }
        val paired = session.server.value
        if (allowed && paired != null) startConnection(paired) else connections.stop()
    }

    // ---- pairing ----

    /** A pairing link opened from outside the app. It is looked at only after [takeIncomingLink]. */
    fun offerIncomingLink(text: String) {
        incomingLink = text
        _state.update { it.copy(hasIncomingLink = true) }
    }

    fun takeIncomingLink() {
        val text = incomingLink ?: return
        incomingLink = null
        _state.update { it.copy(hasIncomingLink = false) }
        submitLink(text)
    }

    fun showProblem(text: UiText?) = _state.update { it.copy(problem = text) }

    /** Look at a scanned or pasted link: reach the PC with its pinned key and show who it is. */
    fun submitLink(text: String, hostOverride: String? = null) {
        if (_state.value.busy) return
        val link = try {
            PairingLink.parse(text.trim())
        } catch (error: PairingLink.Error) {
            _state.update { it.copy(problem = describeLinkError(error.code)) }
            return
        }
        val host = hostOverride?.trim()?.takeIf { it.isNotEmpty() } ?: link.host
        viewModelScope.launch {
            _state.update { it.copy(busy = true, problem = null) }
            try {
                val info = lan.create(ServerEndpoint(host, link.port, link.pin)).serverInfo()
                if (info.serverId != link.serverId) {
                    fail(uiText(R.string.error_wrong_pc))
                    return@launch
                }
                _state.update {
                    it.copy(busy = false, offer = PairingOffer(link.withHost(host), info.displayName))
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                fail(describe(error))
            }
        }
    }

    /** Drop the offer. While the PC is being asked this also hangs up, and the request goes from its screen. */
    fun cancelOffer() {
        val asking = pairingJob?.isActive == true
        pairingJob?.cancel()
        pairingJob = null
        _state.update { it.copy(offer = null, problem = null, busy = it.busy && !asking) }
    }

    fun confirmPairing() {
        val offer = _state.value.offer ?: return
        if (_state.value.busy) return
        pairingJob = viewModelScope.launch {
            _state.update { it.copy(busy = true, problem = null) }
            try {
                val link = offer.link
                val endpoint = ServerEndpoint(link.host, link.port, link.pin)
                val credential = lan.create(endpoint).pair(link.secret, deviceName())
                val paired = PairedServer(
                    serverId = link.serverId,
                    displayName = offer.serverName,
                    host = link.host,
                    port = link.port,
                    pin = link.pin,
                    deviceId = credential.deviceId,
                    token = credential.token,
                )
                try {
                    session.pair(paired)
                } catch (error: Exception) {
                    _state.update { it.copy(busy = false, offer = null, problem = uiText(R.string.error_pairing_not_saved)) }
                    return@launch
                }
                // A connection to the earlier pairing would be left running, and the screen does not ask
                // again when the same PC is paired anew: end it and start this one here.
                connections.stop()
                connections.reset()
                _state.update { AppUiState(loaded = true, paired = paired.info()) }
                if (networkAllowed) startConnection(paired)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                _state.update { it.copy(busy = false, offer = null, problem = describe(error)) }
            }
        }
    }

    /** Forget this PC on this device. The PC keeps listing the device until the administrator removes it. */
    fun forgetServer() {
        connections.stop()
        session.forget()
        connections.reset()
        _state.value = AppUiState(loaded = true)
    }

    // ---- live connection ----

    private fun startConnection(paired: PairedServer) = connections.start(
        scope = viewModelScope,
        paired = paired,
        onMoved = { moved -> remember(moved) },
        onRoute = { _state.update { it.copy(live = it.live.copy(routeProblem = null, modeProblem = null)) } },
        keepToken = ::keepToken,
    )

    /** The PC moved and answered at [moved] with the right key: keep the new address. */
    private fun remember(moved: HostPort) {
        // From the session, not from what the connection was started with: the token may have been replaced since.
        val updated = session.server.value?.copy(host = moved.host, port = moved.port) ?: return
        // A failed write only means we ask the network again next time; the connection is fine.
        if (runCatching { session.moved(updated) }.isSuccess) {
            _state.update { it.copy(paired = updated.info()) }
        }
    }

    /** Store a replacement for the token. False leaves the old one in use. */
    private fun keepToken(token: String): Boolean {
        val paired = session.server.value ?: return false
        return runCatching { session.renewed(paired.copy(token = token)) }.isSuccess
    }

    // ---- navigation ----

    /**
     * Lead to the world point ([x] east, [z] south, meters), called [label] if it has a name. The PC answers with
     * a route on the stream.
     */
    fun setDestination(x: Double, z: Double, label: String? = null) = navigate { it.setDestination(x, z, label) }

    /** What routes should be from now on, for every device of the PC. It answers with the new mode on the stream. */
    fun setNavigationMode(mode: NavigationMode) = navigate(tell = { live, problem -> live.copy(modeProblem = problem) }) { it.setNavigationMode(mode) }

    /** Ask the PC for the cities and companies called [query]; a newer search drops an older one, and an empty one clears it. */
    fun searchPlaces(query: String) {
        searchJob?.cancel()
        val text = query.trim()
        val link = connections.activeLink()
        if (text.isEmpty() || link == null) {
            showSearch(PlaceSearchState())
            return
        }
        showSearch(PlaceSearchState(text, searching = true))
        searchJob = viewModelScope.launch {
            val result = try {
                PlaceSearchState(text, places = link.searchPlaces(text))
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                val missing = error is LanException.Api && error.code == ErrorCode.NOT_FOUND
                PlaceSearchState(text, problem = if (missing) uiText(R.string.nav_no_search) else describe(error))
            }
            showSearch(result)
        }
    }

    private fun showSearch(search: PlaceSearchState) = _state.update { it.copy(live = it.live.copy(search = search)) }

    /** Forget the chosen point and the stops on the way; the job's destination leads again. */
    fun clearDestination() = navigate { it.clearDestination() }

    /** Stop at a world point before the destination, after the stops already there. */
    fun addStop(x: Double, z: Double, label: String?, kind: StopKind?) = navigate { it.addVia(AddVia(x, z, label, kind)) }

    fun removeStop(id: Long) = navigate { it.removeVia(id) }

    /**
     * The gas stations, rest places, repair services or garages of [kind] that are quickest to reach, to choose among. Leads
     * nowhere: the driver picks one and then it is [setDestination].
     */
    suspend fun nearbyStops(kind: StopKind): StopsAnswer {
        val link = connections.activeLink() ?: return StopsAnswer.Problem(uiText(R.string.error_unreachable))
        return try {
            PlacePreview.ofStops(kind, link.nearbyStops(kind))?.let { StopsAnswer.Found(it) }
                ?: StopsAnswer.Problem(uiText(R.string.nav_no_stop))
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            // A PC that does not know the kind refuses the request as a bad one.
            val missing = error is LanException.Api && (error.code == ErrorCode.NOT_FOUND || error.code == ErrorCode.BAD_REQUEST)
            StopsAnswer.Problem(if (missing) uiText(R.string.nav_no_stop) else describe(error))
        }
    }

    /**
     * Lead by the checkpoints the player put on the in-game map. The PC reads them from the game's newest save, so the
     * answer says how old that is.
     */
    suspend fun leadByCheckpoints(): CheckpointsAnswer {
        val link = connections.activeLink() ?: return CheckpointsAnswer.Problem(uiText(R.string.error_unreachable))
        return try {
            answerOf(link.leadByCheckpoints())
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            val words = when ((error as? LanException.Api)?.code) {
                ErrorCode.NOT_FOUND -> uiText(R.string.nav_checkpoints_unreadable)
                ErrorCode.CHECKPOINTS_OFF -> uiText(R.string.nav_checkpoints_off)
                else -> describe(error)
            }
            CheckpointsAnswer.Problem(words)
        }
    }

    private fun answerOf(found: GameCheckpoints): CheckpointsAnswer {
        val minutes = (found.savedAgoS / 60).coerceAtLeast(1)
        val ago = if (minutes < 60) uiText(R.string.nav_time_min, minutes) else uiText(R.string.nav_time_h_min, minutes / 60, minutes % 60)
        val all = found.taken + found.offMap + found.leftOut
        return when {
            all == 0 -> CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_none, ago))
            found.taken == 0 -> CheckpointsAnswer.Problem(uiText(R.string.nav_checkpoints_off_map, ago))
            found.taken < all -> CheckpointsAnswer.Led(uiText(R.string.nav_checkpoints_some, found.taken, all, ago), all = false)
            else -> CheckpointsAnswer.Led(uiText(R.string.nav_checkpoints_all, all, ago), all = true)
        }
    }

    /**
     * The city nearest to a point of the map and its country, for the popup over a place. It is extra: a PC that
     * cannot say (no names on its map, not reachable) gives null and the popup goes without.
     */
    suspend fun whereIs(x: Double, z: Double): Whereabouts? = extra { it.whereIs(x, z) }

    /**
     * How far a point of the map is from the truck by road and by ferry, for the popup over it. Extra as [whereIs] is:
     * null when no road leads there too.
     */
    suspend fun wayTo(x: Double, z: Double): Way? = extra { it.wayTo(x, z) }

    private suspend fun <T> extra(request: suspend (ActiveLink) -> T): T? {
        val link = connections.activeLink() ?: return null
        return try {
            request(link)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            null
        }
    }

    /** [notFound] is what the PC's "not found" means for this request, and [tell] puts what went wrong where it is shown. */
    private fun navigate(
        notFound: UiText? = null,
        tell: (LiveState, UiText?) -> LiveState = { live, problem -> live.copy(routeProblem = problem) },
        request: suspend (ActiveLink) -> Unit,
    ) {
        val link = connections.activeLink() ?: return
        _state.update { it.copy(live = tell(it.live, null)) }
        viewModelScope.launch {
            try {
                request(link)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                val missing = error is LanException.Api && error.code == ErrorCode.NOT_FOUND
                _state.update { it.copy(live = tell(it.live, notFound?.takeIf { missing } ?: describe(error))) }
            }
        }
    }

    // ---- the button box ----

    private val held = mutableMapOf<BoxButton, Job>()

    /** A finger is put on [button], or lifted: until then it is held [down] in the game. */
    fun pressButton(button: BoxButton, down: Boolean) {
        held.remove(button)?.cancel()
        val link = connections.activeLink() ?: return
        // Started at once: a tap that is over before the next turn of the loop is a tap all the same.
        if (down) held[button] = viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) { link.hold(button) }
    }

    private fun fail(message: UiText) = _state.update { it.copy(busy = false, problem = message) }

    override fun onCleared() {
        connections.stop()
    }

    private fun describe(error: Throwable): UiText = when (error) {
        is LanException.PinMismatch -> uiText(R.string.error_pin_mismatch)
        is LanException.Unreachable -> uiText(R.string.error_unreachable)
        is LanException.Api -> when (error.code) {
            ErrorCode.PAIRING_UNAVAILABLE -> uiText(R.string.error_pairing_unavailable)
            ErrorCode.PAIRING_REJECTED -> uiText(R.string.error_pairing_rejected)
            ErrorCode.PAIRING_DENIED -> uiText(R.string.error_pairing_denied)
            ErrorCode.TOO_MANY_DEVICES -> uiText(R.string.error_too_many_devices)
            ErrorCode.TOO_MANY_VIAS -> uiText(R.string.nav_stops_full, MAX_VIAS)
            ErrorCode.TOO_MANY_CONNECTIONS -> uiText(R.string.error_too_many_connections)
            ErrorCode.TOO_MANY_REQUESTS -> uiText(R.string.error_too_many_requests)
            else -> uiText(R.string.error_refused, error.status)
        }
        is LanException.Protocol -> uiText(R.string.error_protocol)
        else -> uiText(R.string.error_generic)
    }

    private fun describeLinkError(code: String): UiText =
        if (code == "NotAPairingLink") uiText(R.string.error_not_pairing_code) else uiText(R.string.error_damaged_code)
}
