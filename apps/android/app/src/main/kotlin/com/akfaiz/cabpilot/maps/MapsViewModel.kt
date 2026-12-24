package com.akfaiz.cabpilot.maps

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.NotEnoughSpaceException
import com.akfaiz.cabpilot.core.domain.ConnectionManager
import com.akfaiz.cabpilot.core.domain.LanApi
import com.akfaiz.cabpilot.core.domain.LanApiFactory
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.MAP_SCHEMA_VERSION
import com.akfaiz.cabpilot.core.data.MapFiles
import com.akfaiz.cabpilot.core.data.MapLibrary
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.ServerEndpoint
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.domain.chooseSavedMap
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText

data class MapsUiState(
    /** Maps on this tablet; they open without the PC. */
    val saved: List<LocalMap> = emptyList(),
    /** Maps the PC offers; null until the PC has answered or failed. */
    val available: List<AvailableMap>? = null,
    /** The PC did not answer the last request for its maps (as opposed to answering with an error). */
    val listFailed: Boolean = false,
    val problem: UiText? = null,
    /** The map being downloaded, and how far along it is (0 to 1). */
    val downloading: AvailableMap? = null,
    val progress: Float = 0f,
    val opening: LocalMap? = null,
    /** The map on screen. Null means the map library is the home screen. */
    val opened: VectorPackage? = null,
    /** The app has just started and the map last looked at is on its way: neither it nor the library is Home yet. */
    val resuming: Boolean = false,
)

/** What decides whether a saved map should open by itself; a change in any of them is a reason to look again. */
private data class FollowInputs(
    val profile: String?,
    val sourceMapId: String?,
    val fresh: Boolean,
    val saved: List<LocalMap>,
    val opening: LocalMap?,
    val downloading: AvailableMap?,
)

/**
 * The map library and the map on screen. "Saved" maps are the ones already downloaded; "available" maps are
 * what the PC offers (vector, schema 3, only). Downloads are explicit and leaving cancels a transfer. The
 * library keeps one package per source, at most four maps, and removes damaged or abandoned files when it
 * is first used (`MapLibrary`).
 */
class MapsViewModel(
    /** Where the packages live; [library] manages this directory. */
    private val directory: File,
    private val library: MapLibrary,
    private val lan: LanApiFactory,
    /** The PC maps are fetched from. Forgetting it closes the open map (see [reset]). */
    private val session: PairedSession,
    /** What the game is doing, for choosing the saved map that fits it ([follow]). */
    private val connections: ConnectionManager,
) : ViewModel() {
    private val _state = MutableStateFlow(MapsUiState())
    val state: StateFlow<MapsUiState> = _state.asStateFlow()

    private var listing: Job? = null
    private var downloading: Job? = null
    private var housekept = false

    /** The game's profile and map inputs as last seen, and the ones a map was already chosen for. */
    private var lastKey: String? = null
    private var handledKey: String? = null

    init {
        // Forgetting the PC must not leave its map open.
        viewModelScope.launch { session.server.collect { if (it == null) reset() } }
        // The map of the profile the game runs opens by itself, once, when it is saved on this tablet. This runs
        // again when the game's profile or map inputs, the freshness, or the library changes.
        viewModelScope.launch {
            combine(connections.state, _state) { live, maps ->
                FollowInputs(live.snapshot?.profile?.id, live.snapshot?.sourceMapId, live.isFresh, maps.saved, maps.opening, maps.downloading)
            }.distinctUntilChanged().collect { follow(connections.state.value.snapshot, it.fresh) }
        }
    }

    /**
     * Housekeeping first, then what is on the tablet; none of it needs the PC. While a PC is paired the map last
     * opened opens again, so the app starts on the map; [follow] changes it if the game turns out to run another.
     */
    fun start() {
        if (housekept) return
        housekept = true
        _state.update { it.copy(resuming = session.server.value != null) }
        viewModelScope.launch {
            val saved = withContext(Dispatchers.IO) { library.cleanup(); library.list() }
            _state.update { it.copy(saved = saved) }
            val last = saved.firstOrNull()
            // Nothing happens here if the game's own map is already being opened.
            if (last != null && session.server.value != null) open(last) else _state.update { it.copy(resuming = false) }
        }
    }

    /**
     * Open the saved map that was built for the profile the game is running, once per profile and map inputs: when
     * the PC reports a different profile or different mods a map is chosen again, but a map the person closed or
     * switched to by hand is left alone until then. Nothing is downloaded; a map that is not saved is a choice
     * for the person to make on the Maps screen. [live] is a connected PC with fresh data.
     */
    fun follow(snapshot: TelemetrySnapshot?, live: Boolean) {
        if (!live || snapshot == null) return
        val key = listOfNotNull(snapshot.profile?.id, snapshot.sourceMapId).takeIf { it.isNotEmpty() }?.joinToString("|") ?: return
        lastKey = key
        if (key == handledKey) return
        val current = _state.value
        // Try again when this settles: the caller runs this whenever the library or these flags change.
        if (current.opening != null || current.downloading != null) return
        val shown = current.opened
        if (shown != null && shown.manifest.matchesMap(snapshot)) {
            handledKey = key
            return
        }
        val pick = chooseSavedMap(current.saved, snapshot) ?: return
        handledKey = key
        if (shown?.manifest?.sha256 != pick.manifest.sha256) open(pick)
    }

    /** Ask the PC which maps it offers. */
    fun refresh() {
        val paired = session.server.value ?: return
        listing?.cancel()
        _state.update { it.copy(problem = null, listFailed = false) }
        listing = viewModelScope.launch {
            try {
                // Only the version this app can read.
                val maps = client(paired).maps(paired.token).filter { it.schemaVersion == MAP_SCHEMA_VERSION }
                _state.update { it.copy(available = maps) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: LanException.Unreachable) {
                // The screen says so beside the list; a second red line would only repeat it.
                _state.update { it.copy(listFailed = true) }
            } catch (e: Exception) {
                _state.update { it.copy(problem = describe(e, R.string.maps_cannot_list)) }
            }
        }
    }

    fun open(item: LocalMap) {
        if (_state.value.opening != null) return
        _state.update { it.copy(problem = null, opening = item) }
        viewModelScope.launch {
            try {
                val pkg = withContext(Dispatchers.IO) {
                    // The listed size is the manifest's; the digest is checked before the archive reader or the renderer sees the file.
                    if (!MapFiles(directory, item.manifest).matches(item.file)) {
                        library.delete(item.manifest.sha256)
                        return@withContext null
                    }
                    VectorPackage.verified(item.manifest, item.file).also { library.markOpened(item.manifest.sha256) }
                }
                if (pkg == null) {
                    _state.update { it.copy(problem = uiText(R.string.maps_damaged)) }
                } else {
                    _state.update { it.copy(opened = pkg) }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _state.update { it.copy(problem = describe(e, R.string.maps_cannot_open)) }
            }
            val saved = withContext(Dispatchers.IO) { library.list() }
            _state.update { it.copy(saved = saved, opening = null, resuming = false) }
        }
    }

    fun delete(item: LocalMap) {
        library.delete(item.manifest.sha256)
        _state.update { it.copy(saved = library.list()) }
    }

    /** Leave the map and go back to the map library. */
    fun close() {
        // Closing is a choice: do not open this profile's map again until the profile or the mods change.
        handledKey = lastKey
        _state.update { it.copy(opened = null) }
    }

    fun download(item: AvailableMap) {
        val paired = session.server.value ?: return
        if (downloading?.isActive == true) return
        _state.update { it.copy(problem = null, downloading = item, progress = 0f) }
        downloading = viewModelScope.launch {
            try {
                val client = client(paired)
                val manifest = client.mapManifest(paired.token, item.mapId)
                if (manifest.sha256 != item.sha256 || manifest.packageSize != item.packageSize || manifest.sourceMapId != item.sourceMapId) {
                    _state.update { it.copy(problem = uiText(R.string.maps_changed)) }
                    return@launch
                }
                val file = client.downloadMap(paired.token, manifest, directory) { done, total ->
                    _state.update { it.copy(progress = (done.toDouble() / total).toFloat()) }
                }
                val pkg = withContext(Dispatchers.IO) {
                    library.save(manifest, file)
                    VectorPackage.verified(manifest, file)
                }
                val saved = withContext(Dispatchers.IO) { library.list() }
                _state.update { it.copy(saved = saved, opened = pkg) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _state.update { it.copy(problem = describe(e, R.string.maps_download_failed)) }
            } finally {
                _state.update { it.copy(downloading = null) }
            }
        }
    }

    /** Stop a transfer; the partial file stays, so the next try resumes. */
    fun cancelDownload() {
        downloading?.cancel()
    }

    private fun reset() {
        listing?.cancel()
        downloading?.cancel()
        lastKey = null
        handledKey = null
        _state.update { MapsUiState(saved = it.saved) }
    }

    private fun client(paired: com.akfaiz.cabpilot.core.domain.PairedServer): LanApi = lan.create(ServerEndpoint(paired.host, paired.port, paired.pin))

    /** What went wrong with the PC or a file, in the app's own words; [fallback] when it is none of the known kinds. */
    private fun describe(error: Throwable, fallback: Int): UiText = when (error) {
        is LanException.Unreachable -> uiText(R.string.error_unreachable)
        is LanException.PinMismatch -> uiText(R.string.error_pin_mismatch)
        is LanException.Protocol -> uiText(R.string.error_protocol)
        is LanException.Api -> when (error.code) {
            ErrorCode.TOO_MANY_DOWNLOADS, ErrorCode.TOO_MANY_CONNECTIONS -> uiText(R.string.error_too_many_connections)
            else -> uiText(R.string.error_refused, error.status)
        }
        is NotEnoughSpaceException -> uiText(R.string.maps_no_space)
        else -> uiText(fallback)
    }
}
