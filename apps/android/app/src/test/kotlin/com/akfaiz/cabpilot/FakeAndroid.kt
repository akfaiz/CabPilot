package com.akfaiz.cabpilot

import android.app.Application
import android.content.Context
import android.content.SharedPreferences
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.TestDispatcher
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.rules.TestWatcher
import org.junit.runner.Description

/**
 * Just enough Android for the JVM: an in-memory SharedPreferences and an Application that
 * hands them out. No Robolectric, so nothing here behaves like a device; see TESTING.md for what that means.
 */
class FakePrefs(initial: Map<String, Any?> = emptyMap()) : SharedPreferences {
    val values = LinkedHashMap<String, Any?>(initial)
    var commits = 0
    var applies = 0

    override fun getAll(): MutableMap<String, *> = values.toMutableMap()
    override fun getString(key: String, defValue: String?): String? = values[key] as String? ?: defValue
    @Suppress("UNCHECKED_CAST")
    override fun getStringSet(key: String, defValues: MutableSet<String>?): MutableSet<String>? = values[key] as MutableSet<String>? ?: defValues
    override fun getInt(key: String, defValue: Int): Int = values[key] as Int? ?: defValue
    override fun getLong(key: String, defValue: Long): Long = values[key] as Long? ?: defValue
    override fun getFloat(key: String, defValue: Float): Float = values[key] as Float? ?: defValue
    override fun getBoolean(key: String, defValue: Boolean): Boolean = values[key] as Boolean? ?: defValue
    override fun contains(key: String): Boolean = values.containsKey(key)
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit

    override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
        private val pending = LinkedHashMap<String, Any?>()
        private val removed = LinkedHashSet<String>()
        private var cleared = false
        override fun putString(key: String, value: String?) = apply { pending[key] = value }
        override fun putStringSet(key: String, values: MutableSet<String>?) = apply { pending[key] = values }
        override fun putInt(key: String, value: Int) = apply { pending[key] = value }
        override fun putLong(key: String, value: Long) = apply { pending[key] = value }
        override fun putFloat(key: String, value: Float) = apply { pending[key] = value }
        override fun putBoolean(key: String, value: Boolean) = apply { pending[key] = value }
        override fun remove(key: String) = apply { removed += key }
        override fun clear() = apply { cleared = true }
        override fun commit(): Boolean {
            flush()
            commits++
            return true
        }
        override fun apply() {
            flush()
            applies++
        }
        private fun flush() {
            if (cleared) values.clear()
            removed.forEach { values.remove(it) }
            values.putAll(pending)
        }
    }
}

/** An Application with in-memory preferences, a private temp `filesDir`, and no system services. */
class FakeApplication : Application() {
    private val preferences = HashMap<String, FakePrefs>()
    val root: File = Files.createTempDirectory("cabpilot-app-test").toFile()

    fun prefs(name: String): FakePrefs = preferences.getOrPut(name) { FakePrefs() }

    override fun getApplicationContext(): Context = this
    override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = prefs(name)
    override fun getFilesDir(): File = File(root, "files").apply { mkdirs() }

    fun cleanUp() {
        root.deleteRecursively()
    }
}

/** Runs `Dispatchers.Main` (where `viewModelScope` lives) on a test dispatcher that does not wait. */
@OptIn(ExperimentalCoroutinesApi::class)
class MainDispatcherRule(val dispatcher: TestDispatcher = UnconfinedTestDispatcher()) : TestWatcher() {
    override fun starting(description: Description) = Dispatchers.setMain(dispatcher)
    override fun finished(description: Description) = Dispatchers.resetMain()
}

/**
 * Cancels what the view model has running and waits until it has stopped. Its coroutines work on other threads and come
 * back to `Dispatchers.Main`; one still doing so while [MainDispatcherRule] resets it fails whichever test is running.
 */
fun ViewModel.cancelAndWait() = runBlocking { viewModelScope.coroutineContext.job.cancelAndJoin() }

/** Polls [condition] on the real clock; the view models do real I/O on other threads. */
fun awaitUntil(seconds: Long = 15, message: String = "condition", condition: () -> Boolean) {
    val deadline = System.nanoTime() + seconds * 1_000_000_000
    while (System.nanoTime() < deadline) {
        if (condition()) return
        Thread.sleep(10)
    }
    throw AssertionError("timed out waiting for $message")
}
