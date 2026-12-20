package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import com.akfaiz.cabpilot.core.domain.CredentialRepository
import com.akfaiz.cabpilot.core.domain.PairedInfo
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.PairedSession
import com.akfaiz.cabpilot.core.domain.info

/** [PairedSession] and [PairedInfo] with an in-memory credential store. Test data is made up. */
class PairedSessionTest {
    private val pc = PairedServer("sid", "My PC", "192.168.1.5", 7443, "pin-value", "dev-1", "token-value")

    private class MemoryStore(var stored: PairedServer? = null) : CredentialRepository {
        var failSave = false
        var clears = 0
        override fun load() = stored
        override fun save(server: PairedServer) {
            check(!failSave) { "could not store the pairing" }
            stored = server
        }
        override fun clear() {
            clears++
            stored = null
        }
    }

    @Test
    fun it_starts_with_what_the_store_holds() {
        assertNull(PairedSession(MemoryStore()).server.value)
        assertEquals(pc, PairedSession(MemoryStore(pc)).server.value)
    }

    @Test
    fun pairing_stores_first_and_then_shows_the_server() {
        val store = MemoryStore()
        val session = PairedSession(store)
        session.pair(pc)
        assertEquals(pc, store.stored)
        assertEquals(pc, session.server.value)
    }

    @Test
    fun a_credential_that_cannot_be_stored_changes_nothing() {
        val store = MemoryStore(pc).apply { failSave = true }
        val session = PairedSession(store)
        assertFailsWith<IllegalStateException> { session.moved(pc.copy(host = "192.168.1.9")) }
        assertEquals(pc, session.server.value)
        assertEquals(pc, store.stored)
    }

    @Test
    fun a_moved_pc_keeps_its_credential_and_the_new_address() {
        val session = PairedSession(MemoryStore(pc))
        session.moved(pc.copy(host = "192.168.1.9", port = 7444))
        assertEquals("192.168.1.9", session.server.value?.host)
        assertEquals(7444, session.server.value?.port)
        assertEquals("token-value", session.server.value?.token)
    }

    @Test
    fun forgetting_clears_the_store_and_the_server() {
        val store = MemoryStore(pc)
        val session = PairedSession(store)
        session.forget()
        assertNull(session.server.value)
        assertNull(store.stored)
        assertEquals(1, store.clears)
    }

    @Test
    fun the_info_for_screens_carries_no_pin_and_no_token() {
        val info = pc.info()
        assertEquals(PairedInfo("sid", "My PC", "192.168.1.5", 7443, "dev-1"), info)
        assertFalse(info.toString().contains("pin-value"))
        assertFalse(info.toString().contains("token-value"))
    }
}
