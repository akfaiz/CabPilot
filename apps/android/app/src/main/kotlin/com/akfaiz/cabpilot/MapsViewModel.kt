package com.akfaiz.cabpilot

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.core.AvailableMap
import com.akfaiz.cabpilot.core.LanClient
import com.akfaiz.cabpilot.core.LanException
import com.akfaiz.cabpilot.core.LocalMap
import com.akfaiz.cabpilot.core.MapFiles
import com.akfaiz.cabpilot.core.MapLibrary
import com.akfaiz.cabpilot.core.ServerEndpoint
import com.akfaiz.cabpilot.core.TelemetrySnapshot
import com.akfaiz.cabpilot.core.chooseSavedMap
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
    /** The map on screen. Null means the dashboard is the home screen. */
    val opened: VectorPackage? = null,
)

/**
 * The map library and the map on screen. "Saved" maps are the ones already downloaded; "available" maps are
 * what the PC offers (vector, schema 2, only). Downloads are explicit and leaving cancels a transfer. The
 * library keeps one package per source, at most four maps, and removes damaged or abandoned files when it
 * is first used (`MapLibrary`).
 */
class MapsViewModel(application: Application) : AndroidViewModel(application) {
    private val directory = File(application.filesDir, "maps")
    private val library = MapLibrary(directory)
    private val _state = MutableStateFlow(MapsUiState())
    val state: StateFlow<MapsUiState> = _state.asStateFlow()

    private var listing: Job? = null
    private var downloading: Job? = null
    private var housekept = false

    /** The game's profile and map inputs as last seen, and the ones a map was already chosen for. */
    private var lastKey: String? = null
    private var handledKey: String? = null

    /** Housekeeping first, then what is on the tablet; none of it needs the PC. */
    fun start() {
        if (housekept) return
        housekept = true
        viewModelScope.launch {
            val saved = withContext(Dispatchers.IO) { library.cleanup(); library.list() }
            _state.update { it.copy(saved = saved) }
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
    fun refresh(paired: PairedServer) {
        listing?.cancel()
        _state.update { it.copy(problem = null, listFailed = false) }
        listing = viewModelScope.launch {
            try {
                // Only the version this app can read; a newer server's other kinds are not offered.
                val maps = client(paired).maps(paired.token).filter { it.schemaVersion == 3 }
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
            _state.update { it.copy(saved = saved, opening = null) }
        }
    }

    fun delete(item: LocalMap) {
        library.delete(item.manifest.sha256)
        _state.update { it.copy(saved = library.list()) }
    }

    /** Leave the map and go back to the dashboard. */
    fun close() {
        // Closing is a choice: do not open this profile's map again until the profile or the mods change.
        handledKey = lastKey
        _state.update { it.copy(opened = null) }
    }

    fun download(paired: PairedServer, item: AvailableMap) {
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
                _state.update { it.copy(problem = describe(e, R.string.maps_cannot_open)) }
            } finally {
                _state.update { it.copy(downloading = null) }
            }
        }
    }

    /** Stop a transfer; the partial file stays, so the next try resumes. */
    fun cancelDownload() {
        downloading?.cancel()
    }

    /** Forgetting the PC must not leave its map open. */
    fun reset() {
        listing?.cancel()
        downloading?.cancel()
        lastKey = null
        handledKey = null
        _state.update { MapsUiState(saved = it.saved) }
    }

    private fun client(paired: PairedServer) = LanClient(ServerEndpoint(paired.host, paired.port, paired.pin))

    /** What went wrong with the PC or a file, in the app's own words; [fallback] when it is none of the known kinds. */
    private fun describe(error: Throwable, fallback: Int): UiText = when (error) {
        is LanException.Unreachable -> uiText(R.string.error_unreachable)
        is LanException.PinMismatch -> uiText(R.string.error_pin_mismatch)
        is LanException.Protocol -> uiText(R.string.error_protocol)
        is LanException.Api -> uiText(R.string.error_refused, error.status)
        else -> uiText(fallback)
    }
}
