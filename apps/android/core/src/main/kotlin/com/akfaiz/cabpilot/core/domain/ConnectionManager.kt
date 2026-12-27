package com.akfaiz.cabpilot.core.domain

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.SendChannel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** What the connection to the paired PC is doing, in words the UI can show. */
enum class LinkState { CONNECTING, CONNECTED, WAITING_TO_RETRY, NEEDS_REPAIR, IDENTITY_CHANGED }

/** The live side of the link to the PC: the connection, the latest telemetry and the route the PC works out. */
data class LiveConnection(
    val link: LinkState = LinkState.CONNECTING,
    val snapshot: TelemetrySnapshot? = null,
    val freshness: Freshness = Freshness.OFFLINE,
    /** The CabPilot route the PC works out; null until the stream has sent it. */
    val route: RouteUpdate? = null,
    /** The turn announcements made on this connection that still hold, oldest first, numbered over all connections. */
    val cues: List<Cue> = emptyList(),
    /** Whether the PC can press buttons in the game; null until the stream has told, which a PC without a button box never does. */
    val controls: ControlsState? = null,
    /** Whether the PC works out the next turn on a route: false for one that is too old. Null until one has greeted. */
    val guides: Boolean? = null,
    /** The last attempt was turned away because the PC already serves as many devices as it takes. */
    val pcBusy: Boolean = false,
) {
    /** Connected to the PC and the latest data is current: the only state in which a truck may be drawn. */
    val isFresh: Boolean get() = link == LinkState.CONNECTED && freshness == Freshness.LIVE
}

/** The open connection to the PC, for the few things a device asks of it besides listening. */
class ActiveLink internal constructor(
    private val api: LanApi,
    private val token: String,
    private val inputs: SendChannel<ControlsInput>,
) {
    /**
     * Holds [button] down in the game until this is cancelled. The PC is told again and again that the finger is still
     * there, so that nothing stays down when the network goes; it does not press a second time for it.
     */
    suspend fun hold(button: BoxButton): Nothing {
        inputs.trySend(ControlsInput(button, ButtonAction.PRESS))
        try {
            while (true) {
                delay(HOLD_EVERY_MS)
                inputs.trySend(ControlsInput(button, ButtonAction.HOLD))
            }
        } finally {
            inputs.trySend(ControlsInput(button, ButtonAction.RELEASE))
        }
    }

    /** Lead to the world point ([x] east, [z] south, meters). The PC answers with a route on the stream. */
    suspend fun setDestination(x: Double, z: Double, label: String? = null) = api.setDestination(token, x, z, label)

    /** What routes should be from now on, for every device. The PC says so on the stream, and leads anew. */
    suspend fun setNavigationMode(mode: NavigationMode) = api.setNavigationMode(token, mode)

    /** The cities and companies of the running map called [query], best first. */
    suspend fun searchPlaces(query: String) = api.searchPlaces(token, query)

    /** Forget the chosen point and the stops on the way; the job's destination leads again. */
    suspend fun clearDestination() = api.clearDestination(token)

    /** Stop at a place before the destination, after the stops already there. */
    suspend fun addVia(via: AddVia) = api.addVia(token, via)

    /** Leave out the stop [id]. */
    suspend fun removeVia(id: Long) = api.removeVia(token, id)

    /** Lead by the checkpoints of the in-game map, as the game's newest save has them. The route arrives on the stream. */
    suspend fun leadByCheckpoints() = api.leadByCheckpoints(token)

    /** The stops of [kind] that are quickest to reach, the quickest first, to choose among. */
    suspend fun nearbyStops(kind: StopKind) = api.nearbyStops(token, kind)

    /** The city nearest to a point of the map and its country. */
    suspend fun whereIs(x: Double, z: Double) = api.whereIs(token, x, z)

    /** How far a point of the map is from the truck by road and by ferry or train. */
    suspend fun wayTo(x: Double, z: Double) = api.wayTo(token, x, z)

    private companion object {
        /** The PC lets go after 600 ms without a word. */
        const val HOLD_EVERY_MS = 200L
    }
}

/**
 * Keeps one paired PC connected: tries its addresses with the pinned key, listens once for the PC on the network
 * when none answers, backs off between rounds, and stops for good when the PC no longer knows this device or
 * answers with a different key. It owns the telemetry tracker, so freshness is decided here and nowhere else.
 *
 * Pure Kotlin: the Android pieces (discovery, the clock) come in through the constructor.
 */
class ConnectionManager(
    private val lan: LanApiFactory,
    private val finder: ServerFinder,
    clockMs: () -> Long,
    /** How long to listen for the PC's announcement when it cannot be reached. */
    private val discoveryMs: Long = DISCOVERY_MS,
) {
    private val tracker = TelemetryTracker(clockMs)
    private val cues = CueTracker()
    private val _state = MutableStateFlow(LiveConnection())
    val state: StateFlow<LiveConnection> = _state.asStateFlow()

    private var connection: Job? = null

    /** The credential was replaced since the app started; once is enough. */
    private var renewed = false

    /** The connection the stream runs on. Null while not connected. */
    private var active: ActiveLink? = null

    /** The open connection, or null when there is none. */
    fun activeLink(): ActiveLink? = active

    /** How one round of connection attempts ended. */
    private sealed interface Round {
        /** Connected, and the connection has since ended. */
        data object Ended : Round

        /** The PC said this device is no longer paired. */
        data object Unauthorized : Round

        /** No address worked. [unreachable] is false when every answer was a different key. */
        data class Failed(val unreachable: Boolean) : Round
    }

    /**
     * Starts the loop in [scope] unless it is already running. [onMoved] is told the address to keep when the PC
     * answered at a new one, and [onRoute] when the stream delivered a route.
     *
     * With [keepToken], the token is replaced by a new one the first time the PC is reached. [keepToken] stores it
     * and says whether it could; a token that was not stored is not used, and the PC goes on taking the old one.
     */
    fun start(
        scope: CoroutineScope,
        paired: PairedServer,
        onMoved: (HostPort) -> Unit,
        onRoute: () -> Unit,
        keepToken: ((String) -> Boolean)? = null,
    ) {
        if (connection?.isActive == true) return
        connection = scope.launch {
            val selector = EndpointSelector(paired.serverId, HostPort(paired.host, paired.port))
            var backoffMs = INITIAL_BACKOFF_MS
            val ticker = launch {
                while (true) {
                    delay(TICK_MS)
                    publish(null)
                }
            }
            var token = paired.token
            val tokenFor: suspend (LanApi) -> String = { client ->
                if (keepToken != null && !renewed) {
                    try {
                        val fresh = client.refresh(token).token
                        if (keepToken(fresh)) {
                            token = fresh
                            renewed = true
                        }
                    } catch (_: LanException.Api) {
                        // The token in hand still works, or the stream will say that it does not.
                    }
                }
                token
            }
            try {
                while (true) {
                    setLink(LinkState.CONNECTING)
                    var round = tryAddresses(paired, selector, tokenFor, onMoved, onRoute) { backoffMs = INITIAL_BACKOFF_MS }
                    if (round is Round.Failed) {
                        // The PC may have moved. Ask the network once per round; a new address is
                        // tried at once and saved only after it connects with the pinned key.
                        val found = runCatching { finder.find(paired.serverId, discoveryMs) }.getOrDefault(emptyList())
                        // Stopped while listening: that was caught too, and nothing may follow it.
                        ensureActive()
                        if (selector.offer(found)) {
                            round = tryAddresses(paired, selector, tokenFor, onMoved, onRoute) { backoffMs = INITIAL_BACKOFF_MS }
                        }
                    }
                    when (round) {
                        Round.Unauthorized -> {
                            setLink(LinkState.NEEDS_REPAIR)
                            return@launch
                        }
                        // Never retry silently: every address answered with a different key, so this
                        // is either another PC at the old address or an attack.
                        is Round.Failed -> if (!round.unreachable) {
                            setLink(LinkState.IDENTITY_CHANGED)
                            return@launch
                        }
                        Round.Ended -> Unit
                    }
                    setLink(LinkState.WAITING_TO_RETRY)
                    delay(backoffMs)
                    backoffMs = (backoffMs * 2).coerceAtMost(MAX_BACKOFF_MS)
                }
            } finally {
                ticker.cancel()
            }
        }
    }

    /** Stops the loop. The last state stays as it was. */
    fun stop() {
        connection?.cancel()
        connection = null
        active = null
    }

    /** Back to "never connected": a new pairing, or none, starts from nothing. */
    fun reset() {
        tracker.reset()
        _state.value = LiveConnection()
    }

    /** Tries each address in turn with the pinned key. Stops at the first that connects. */
    private suspend fun tryAddresses(
        paired: PairedServer,
        selector: EndpointSelector,
        tokenFor: suspend (LanApi) -> String,
        onMoved: (HostPort) -> Unit,
        onRoute: () -> Unit,
        onConnected: () -> Unit,
    ): Round {
        var sawUnreachable = false
        var sawUnauthorized = false
        for (address in selector.candidates()) {
            val client = lan.create(ServerEndpoint(address.host, address.port, paired.pin))
            _state.update { it.copy(pcBusy = false) }
            // Each stream has its own: a press meant for one that has ended is not made on the next.
            val inputs = Channel<ControlsInput>(Channel.UNLIMITED)
            try {
                val token = tokenFor(client)
                client.stream(token, inputs).collect { event ->
                    when (event) {
                        is StreamEvent.Hello -> {
                            active = ActiveLink(client, token, inputs)
                            _state.update { it.copy(route = null, cues = emptyList(), controls = null, guides = event.guidance) }
                            tracker.beginConnection()
                            cues.beginConnection()
                            onConnected()
                            setLink(LinkState.CONNECTED)
                            selector.connected(address)?.let(onMoved)
                        }
                        is StreamEvent.Snapshot -> publish(event.snapshot)
                        is StreamEvent.Status -> Unit // the snapshot carries the status too
                        is StreamEvent.Route -> {
                            _state.update { it.copy(route = event.route) }
                            onRoute()
                        }
                        is StreamEvent.Controls -> _state.update { it.copy(controls = event.state) }
                        is StreamEvent.Bye -> Unit // the close that follows ends the collect
                        is StreamEvent.Unknown -> Unit
                    }
                }
                currentCoroutineContext().ensureActive()
                active = null
                return Round.Ended
            } catch (error: CancellationException) {
                active = null
                throw error
            } catch (error: LanException) {
                // Stopping closes the socket, which can be told as a failure, or as the end of the stream above,
                // before the cancellation is. A stopped loop changes nothing any more.
                currentCoroutineContext().ensureActive()
                when (error) {
                    // Another machine answers here. Try the other addresses before giving up.
                    is LanException.PinMismatch -> Unit
                    is LanException.Api -> {
                        if (error.isUnauthorized) sawUnauthorized = true else sawUnreachable = true
                        if (error.code == ErrorCode.TOO_MANY_CONNECTIONS) _state.update { it.copy(pcBusy = true) }
                    }
                    else -> sawUnreachable = true
                }
            } finally {
                inputs.close()
            }
        }
        return if (sawUnauthorized) Round.Unauthorized else Round.Failed(unreachable = sawUnreachable)
    }

    private fun setLink(link: LinkState) = _state.update { it.copy(link = link) }

    private fun publish(snapshot: TelemetrySnapshot?) {
        val said = snapshot?.takeIf(tracker::accept)?.let { cues.accept(it.guidance?.cues.orEmpty()) }
        val freshness = tracker.freshness()
        val latest = tracker.snapshot
        _state.update { it.copy(snapshot = latest, freshness = freshness, cues = said ?: it.cues) }
    }

    companion object {
        /** How long to listen for the PC's announcement when it cannot be reached. */
        const val DISCOVERY_MS = 3_000L
        private const val TICK_MS = 250L
        private const val INITIAL_BACKOFF_MS = 1_000L
        private const val MAX_BACKOFF_MS = 15_000L
    }
}
