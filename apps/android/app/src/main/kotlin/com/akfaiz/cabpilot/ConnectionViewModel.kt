package com.akfaiz.cabpilot

import android.app.Application
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.EndpointSelector
import com.akfaiz.cabpilot.core.ErrorCode
import com.akfaiz.cabpilot.core.Freshness
import com.akfaiz.cabpilot.core.HostPort
import com.akfaiz.cabpilot.core.LanClient
import com.akfaiz.cabpilot.core.LanException
import com.akfaiz.cabpilot.core.PairingLink
import com.akfaiz.cabpilot.core.RouteUpdate
import com.akfaiz.cabpilot.core.ServerEndpoint
import com.akfaiz.cabpilot.core.ServerFinder
import com.akfaiz.cabpilot.core.StreamEvent
import com.akfaiz.cabpilot.core.TelemetrySnapshot
import com.akfaiz.cabpilot.core.TelemetryTracker
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** The user is looking at a PC they have not paired with yet. */
data class PairingOffer(val link: PairingLink, val serverName: String)

/** What the connection to the paired PC is doing, in words the UI can show. */
enum class LinkState { CONNECTING, CONNECTED, WAITING_TO_RETRY, NEEDS_REPAIR, IDENTITY_CHANGED }

data class LiveState(
    val link: LinkState = LinkState.CONNECTING,
    val snapshot: TelemetrySnapshot? = null,
    val freshness: Freshness = Freshness.OFFLINE,
    /** The CabPilot route the PC works out; null until the stream has sent it. */
    val route: RouteUpdate? = null,
    /** Why the PC did not take the last destination request; cleared by the next request. */
    val routeProblem: UiText? = null,
)

data class AppUiState(
    val loaded: Boolean = false,
    val paired: PairedServer? = null,
    val offer: PairingOffer? = null,
    val busy: Boolean = false,
    /** A pairing link arrived from outside the app and waits for the network permission. */
    val hasIncomingLink: Boolean = false,
    /** A problem to show on the pairing screens. */
    val problem: UiText? = null,
    val live: LiveState = LiveState(),
)

class ConnectionViewModel(application: Application) : AndroidViewModel(application) {
    private val store = CredentialStore(application)
    private val finder: ServerFinder = NsdServerFinder(application)
    private val _state = MutableStateFlow(AppUiState())
    val state: StateFlow<AppUiState> = _state.asStateFlow()

    private var connection: Job? = null

    /** The connection the stream runs on, for the few things a device asks of the PC. Null while not connected. */
    private var active: Pair<LanClient, String>? = null

    // A link from another app holds a one-use secret: kept in memory only, never in saved state.
    private var incomingLink: String? = null
    private val tracker = TelemetryTracker(clockMs = { System.nanoTime() / 1_000_000 })

    init {
        val paired = store.load()
        _state.value = AppUiState(loaded = true, paired = paired)
    }

    /**
     * Starts or stops the live connection. The screen calls this when it knows the local network
     * permission state, because Android 17 blocks LAN traffic without it.
     */
    fun setLocalNetworkAllowed(allowed: Boolean) {
        val paired = _state.value.paired
        if (allowed && paired != null) startConnection(paired) else stopConnection()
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

    fun showProblem(text: UiText) = _state.update { it.copy(problem = text) }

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
                val info = LanClient(ServerEndpoint(host, link.port, link.pin)).serverInfo()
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

    fun cancelOffer() = _state.update { it.copy(offer = null, problem = null) }

    fun confirmPairing() {
        val offer = _state.value.offer ?: return
        if (_state.value.busy) return
        viewModelScope.launch {
            _state.update { it.copy(busy = true, problem = null) }
            try {
                val link = offer.link
                val endpoint = ServerEndpoint(link.host, link.port, link.pin)
                val credential = LanClient(endpoint).pair(link.secret, deviceName())
                val paired = PairedServer(
                    serverId = link.serverId,
                    displayName = offer.serverName,
                    host = link.host,
                    port = link.port,
                    pin = link.pin,
                    deviceId = credential.deviceId,
                    token = credential.token,
                )
                store.save(paired)
                tracker.reset()
                _state.update { AppUiState(loaded = true, paired = paired) }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                _state.update { it.copy(busy = false, offer = null, problem = describe(error)) }
            }
        }
    }

    /** Forget this PC on this device. The PC keeps listing the device until the administrator removes it. */
    fun forgetServer() {
        stopConnection()
        store.clear()
        tracker.reset()
        _state.value = AppUiState(loaded = true)
    }

    // ---- live connection ----

    /** How one round of connection attempts ended. */
    private sealed interface Round {
        /** Connected, and the connection has since ended. */
        data object Ended : Round

        /** The PC said this device is no longer paired. */
        data object Unauthorized : Round

        /** No address worked. [unreachable] is false when every answer was a different key. */
        data class Failed(val unreachable: Boolean) : Round
    }

    private fun startConnection(paired: PairedServer) {
        if (connection?.isActive == true) return
        connection = viewModelScope.launch {
            val selector = EndpointSelector(paired.serverId, HostPort(paired.host, paired.port))
            var backoffMs = 1_000L
            val ticker = launch {
                while (true) {
                    delay(250)
                    publish(null)
                }
            }
            try {
                while (true) {
                    setLink(LinkState.CONNECTING)
                    var round = tryAddresses(paired, selector) { backoffMs = 1_000 }
                    if (round is Round.Failed) {
                        // The PC may have moved. Ask the network once per round; a new address is
                        // tried at once and saved only after it connects with the pinned key.
                        val found = runCatching { finder.find(paired.serverId, DISCOVERY_MS) }.getOrDefault(emptyList())
                        if (selector.offer(found)) round = tryAddresses(paired, selector) { backoffMs = 1_000 }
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
                    backoffMs = (backoffMs * 2).coerceAtMost(15_000)
                }
            } finally {
                ticker.cancel()
            }
        }
    }

    /** Tries each address in turn with the pinned key. Stops at the first that connects. */
    private suspend fun tryAddresses(
        paired: PairedServer,
        selector: EndpointSelector,
        onConnected: () -> Unit,
    ): Round {
        var sawUnreachable = false
        var sawUnauthorized = false
        for (address in selector.candidates()) {
            val client = LanClient(ServerEndpoint(address.host, address.port, paired.pin))
            try {
                client.stream(paired.token).collect { event ->
                    when (event) {
                        is StreamEvent.Hello -> {
                            active = client to paired.token
                            _state.update { it.copy(live = it.live.copy(route = null)) }
                            tracker.beginConnection()
                            onConnected()
                            setLink(LinkState.CONNECTED)
                            selector.connected(address)?.let { moved -> remember(paired, moved) }
                        }
                        is StreamEvent.Snapshot -> publish(event.snapshot)
                        is StreamEvent.Status -> Unit // the snapshot carries the status too
                        is StreamEvent.Route -> _state.update { it.copy(live = it.live.copy(route = event.route, routeProblem = null)) }
                        is StreamEvent.Bye -> Unit // the close that follows ends the collect
                        is StreamEvent.Unknown -> Unit
                    }
                }
                active = null
                return Round.Ended
            } catch (error: CancellationException) {
                active = null
                throw error
            } catch (_: LanException.PinMismatch) {
                // Another machine answers here. Try the other addresses before giving up.
            } catch (error: LanException.Api) {
                if (error.isUnauthorized) sawUnauthorized = true else sawUnreachable = true
            } catch (_: LanException) {
                sawUnreachable = true
            }
        }
        return if (sawUnauthorized) Round.Unauthorized else Round.Failed(unreachable = sawUnreachable)
    }

    /** The PC moved and answered at [moved] with the right key: keep the new address. */
    private fun remember(paired: PairedServer, moved: HostPort) {
        val updated = paired.copy(host = moved.host, port = moved.port)
        // A failed write only means we ask the network again next time; the connection is fine.
        if (runCatching { store.save(updated) }.isSuccess) {
            _state.update { it.copy(paired = updated) }
        }
    }

    private fun stopConnection() {
        connection?.cancel()
        connection = null
        active = null
    }

    // ---- navigation ----

    /** Lead to the world point ([x] east, [z] south, meters). The PC answers with a route on the stream. */
    fun setDestination(x: Double, z: Double) = navigate { client, token -> client.setDestination(token, x, z) }

    /** Forget the chosen point; the job's destination leads again. */
    fun clearDestination() = navigate { client, token -> client.clearDestination(token) }

    private fun navigate(request: suspend (LanClient, String) -> Unit) {
        val (client, token) = active ?: return
        _state.update { it.copy(live = it.live.copy(routeProblem = null)) }
        viewModelScope.launch {
            try {
                request(client, token)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                _state.update { it.copy(live = it.live.copy(routeProblem = describe(error))) }
            }
        }
    }

    private fun setLink(link: LinkState) = _state.update { it.copy(live = it.live.copy(link = link)) }

    private fun publish(snapshot: TelemetrySnapshot?) {
        if (snapshot != null) tracker.accept(snapshot)
        val freshness = tracker.freshness()
        val latest = tracker.snapshot
        _state.update { it.copy(live = it.live.copy(snapshot = latest, freshness = freshness)) }
    }

    private fun fail(message: UiText) = _state.update { it.copy(busy = false, problem = message) }

    private fun deviceName(): String = "${Build.MANUFACTURER} ${Build.MODEL}".trim().take(48)

    private companion object {
        /** How long to listen for the PC's announcement when it cannot be reached. */
        const val DISCOVERY_MS = 3_000L
    }

    override fun onCleared() {
        stopConnection()
    }

    private fun describe(error: Throwable): UiText = when (error) {
        is LanException.PinMismatch -> uiText(R.string.error_pin_mismatch)
        is LanException.Unreachable -> uiText(R.string.error_unreachable)
        is LanException.Api -> when (error.code) {
            ErrorCode.PAIRING_UNAVAILABLE -> uiText(R.string.error_pairing_unavailable)
            ErrorCode.PAIRING_REJECTED -> uiText(R.string.error_pairing_rejected)
            ErrorCode.PAIRING_DENIED -> uiText(R.string.error_pairing_denied)
            ErrorCode.TOO_MANY_CONNECTIONS -> uiText(R.string.error_too_many_connections)
            else -> uiText(R.string.error_refused, error.status)
        }
        is LanException.Protocol -> uiText(R.string.error_protocol)
        else -> uiText(R.string.error_generic)
    }

    private fun describeLinkError(code: String): UiText =
        if (code == "NotAPairingLink") uiText(R.string.error_not_pairing_code) else uiText(R.string.error_damaged_code)
}
