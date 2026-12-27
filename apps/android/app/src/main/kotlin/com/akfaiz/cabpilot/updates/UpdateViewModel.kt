package com.akfaiz.cabpilot.updates

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.AppReleases
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.AppVersion
import com.akfaiz.cabpilot.core.domain.DamagedDownloadException
import com.akfaiz.cabpilot.core.domain.NotEnoughSpaceException
import com.akfaiz.cabpilot.core.domain.ReleaseOffer
import com.akfaiz.cabpilot.core.domain.UnreadableReleaseException
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class UpdateUiState(
    /** This copy of the app can be updated. */
    val supported: Boolean = false,
    /** The newer version there is, if any. */
    val offered: String? = null,
    val checking: Boolean = false,
    /** An answer came: without [offered] this is the newest version. */
    val checked: Boolean = false,
    /** How far the download is, 0 to 1; null while there is none. */
    val progress: Float? = null,
    val problem: UiText? = null,
)

/**
 * Looks for a newer version of the app when it is opened, at most once a day and only while the setting is on. It is
 * downloaded on request, checked, and handed to Android, which installs it.
 */
class UpdateViewModel(
    private val releases: AppReleases,
    /** Null when this copy cannot be updated. */
    private val installed: AppVersion?,
    private val fileName: (AppVersion) -> String,
    /** Where the download is kept until it is installed. */
    private val directory: File,
    private val settings: StateFlow<AppSettings>,
    private val clockMs: () -> Long,
    private val install: (File) -> Unit,
) : ViewModel() {
    private val _state = MutableStateFlow(UpdateUiState(supported = installed != null))
    val state: StateFlow<UpdateUiState> = _state.asStateFlow()

    private var offer: ReleaseOffer? = null
    private var checking: Job? = null
    private var downloading: Job? = null
    private var nextCheckMs: Long? = null

    init {
        // Also when it is switched on.
        viewModelScope.launch { settings.map { it.checkForUpdates }.distinctUntilChanged().collect { if (it) checkIfDue() } }
    }

    /** The app came to the front. Without an answer nothing is said: a tablet in a truck may well have no Internet. */
    fun checkIfDue() {
        val next = nextCheckMs
        if (settings.value.checkForUpdates && (next == null || clockMs() >= next)) look(asked = false)
    }

    fun check() = look(asked = true)

    private fun look(asked: Boolean) {
        val installed = installed ?: return
        if (checking?.isActive == true || downloading?.isActive == true) return
        _state.update { it.copy(checking = true, problem = null) }
        checking = viewModelScope.launch {
            try {
                val found = releases.newest(installed, fileName)
                offer = found
                nextCheckMs = clockMs() + CHECK_EVERY_MS
                _state.update { it.copy(offered = found?.version?.toString(), checked = true) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: IOException) {
                nextCheckMs = clockMs() + RETRY_AFTER_MS
                if (asked) _state.update { it.copy(problem = describe(e)) }
            } finally {
                _state.update { it.copy(checking = false) }
            }
        }
    }

    /** Fetch the version on offer, unless it is here already, and let Android ask whether to install it. */
    fun update() {
        val offer = offer ?: return
        if (checking?.isActive == true || downloading?.isActive == true) return
        _state.update { it.copy(progress = 0f, problem = null) }
        downloading = viewModelScope.launch {
            try {
                val apk = releases.download(offer, directory) { done -> _state.update { it.copy(progress = done) } }
                install(apk)
            } catch (e: CancellationException) {
                throw e
            } catch (e: IOException) {
                _state.update { it.copy(problem = describe(e)) }
            } catch (_: RuntimeException) {
                // No installer, or one this device does not let the app open.
                _state.update { it.copy(problem = uiText(R.string.update_cannot_install)) }
            } finally {
                _state.update { it.copy(progress = null) }
            }
        }
    }

    fun cancel() {
        downloading?.cancel()
    }

    private fun describe(error: IOException): UiText = when (error) {
        is UnreadableReleaseException -> uiText(R.string.update_unreadable)
        is DamagedDownloadException -> uiText(R.string.update_damaged)
        is NotEnoughSpaceException -> uiText(R.string.update_no_space)
        else -> uiText(R.string.update_unreachable)
    }

    private companion object {
        const val CHECK_EVERY_MS = 24L * 60 * 60 * 1000
        const val RETRY_AFTER_MS = 60L * 60 * 1000
    }
}
