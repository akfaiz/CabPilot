package com.akfaiz.cabpilot

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import com.akfaiz.cabpilot.data.CredentialStore

/**
 * [CredentialStore] without the Keystore: only what does not need a key.
 * Encrypting and decrypting need a device; see TESTING.md.
 */
class CredentialStoreCharacterizationTest {
    private lateinit var app: FakeApplication

    @Before fun setUp() { app = FakeApplication() }
    @After fun tearDown() { app.cleanUp() }

    @Test
    fun nothing_stored_means_unpaired() {
        assertNull(CredentialStore(app).load())
    }

    @Test
    fun clearing_removes_the_record_with_commit_so_the_caller_knows_it_reached_storage() {
        app.prefs("paired_server").edit().putString("server", "stored").apply()
        CredentialStore(app).clear()
        assertFalse(app.prefs("paired_server").contains("server"))
        assertEquals(1, app.prefs("paired_server").commits)
    }
}
