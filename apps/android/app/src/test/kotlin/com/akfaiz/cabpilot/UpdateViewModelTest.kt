package com.akfaiz.cabpilot

import com.akfaiz.cabpilot.core.domain.AppReleases
import com.akfaiz.cabpilot.core.domain.AppSettings
import com.akfaiz.cabpilot.core.domain.AppVersion
import com.akfaiz.cabpilot.core.domain.DamagedDownloadException
import com.akfaiz.cabpilot.core.domain.ReleaseOffer
import com.akfaiz.cabpilot.ui.uiText
import com.akfaiz.cabpilot.updates.UpdateUiState
import com.akfaiz.cabpilot.updates.UpdateViewModel
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

/** When the app looks for a newer version of itself, and what it does with one. */
@OptIn(ExperimentalCoroutinesApi::class)
class UpdateViewModelTest {
    private val installed = AppVersion.parse("0.1.0")!!
    private val newer = ReleaseOffer(AppVersion.parse("0.2.0")!!, "app.apk", 10, "ab".repeat(32))
    private val settings = MutableStateFlow(AppSettings())
    private val opened = mutableListOf<File>()
    private var now = 0L

    private inner class Releases : AppReleases {
        var checks = 0
        var answer: () -> ReleaseOffer? = { newer }
        var file: suspend ((Float) -> Unit) -> File = { File("app.apk") }

        override suspend fun newest(installed: AppVersion, file: (AppVersion) -> String): ReleaseOffer? {
            checks++
            return answer()
        }

        override suspend fun download(offer: ReleaseOffer, directory: File, progress: (Float) -> Unit) = file(progress)
    }

    private val releases = Releases()

    private fun model(installed: AppVersion? = this.installed, install: (File) -> Unit = { opened += it }) =
        UpdateViewModel(releases, installed, { "app.apk" }, File("updates"), settings, { now }, install)

    @Before
    fun setUp() = Dispatchers.setMain(Dispatchers.Unconfined)

    @After
    fun tearDown() = Dispatchers.resetMain()

    @Test
    fun it_looks_once_a_day_and_an_hour_after_a_failure() {
        val model = model()
        assertEquals("0.2.0", model.state.value.offered)
        model.checkIfDue()
        assertEquals(1, releases.checks)
        now += 24 * HOUR
        releases.answer = { throw IOException("offline") }
        model.checkIfDue()
        assertEquals(2, releases.checks)
        // Nobody asked, so nothing is said; the version found before is still there.
        assertEquals(UpdateUiState(supported = true, offered = "0.2.0", checked = true), model.state.value)
        now += HOUR - 1
        model.checkIfDue()
        assertEquals(2, releases.checks)
        now += 1
        model.checkIfDue()
        assertEquals(3, releases.checks)
    }

    @Test
    fun it_never_looks_by_itself_while_switched_off_nor_at_all_in_a_debug_build() {
        settings.value = AppSettings(checkForUpdates = false)
        val model = model()
        model.checkIfDue()
        assertEquals(0, releases.checks)
        settings.value = AppSettings()
        assertEquals(1, releases.checks)

        val debug = model(installed = null)
        debug.checkIfDue()
        debug.check()
        assertEquals(1, releases.checks)
        assertFalse(debug.state.value.supported)
    }

    @Test
    fun a_failure_is_told_to_the_one_who_asked() {
        settings.value = AppSettings(checkForUpdates = false)
        releases.answer = { throw IOException("offline") }
        val model = model()
        model.check()
        assertEquals(uiText(R.string.update_unreachable), model.state.value.problem)
        releases.answer = { null }
        model.check()
        assertEquals(UpdateUiState(supported = true, checked = true), model.state.value)
    }

    @Test
    fun a_download_goes_to_the_installer_and_shows_how_far_it_is() {
        val end = CompletableDeferred<Unit>()
        releases.file = { progress -> progress(0.4f); end.await(); File("app.apk") }
        val model = model()
        model.update()
        assertEquals(0.4f, model.state.value.progress)
        model.update()
        end.complete(Unit)
        assertNull(model.state.value.progress)
        assertEquals(listOf(File("app.apk")), opened)
    }

    @Test
    fun a_cancelled_or_damaged_download_installs_nothing_and_can_be_tried_again() {
        releases.file = { CompletableDeferred<File>().await() }
        val model = model()
        model.update()
        model.cancel()
        assertEquals(UpdateUiState(supported = true, offered = "0.2.0", checked = true), model.state.value)
        releases.file = { throw DamagedDownloadException() }
        model.update()
        assertEquals(uiText(R.string.update_damaged), model.state.value.problem)
        assertEquals(emptyList<File>(), opened)
        releases.file = { File("app.apk") }
        model.update()
        assertNull(model.state.value.problem)
        assertEquals(1, opened.size)
    }

    @Test
    fun a_device_without_an_installer_says_so() {
        val model = model(install = { throw IllegalStateException("none") })
        model.update()
        assertEquals(uiText(R.string.update_cannot_install), model.state.value.problem)
    }

    private companion object {
        const val HOUR = 60L * 60 * 1000
    }
}
