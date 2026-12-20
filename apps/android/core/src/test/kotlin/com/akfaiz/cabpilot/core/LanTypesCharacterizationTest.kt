package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.HostPort
import com.akfaiz.cabpilot.core.domain.LanException
import com.akfaiz.cabpilot.core.domain.ServerEndpoint

/** The small value types of LanClient.kt. */
class LanTypesCharacterizationTest {
    private val pin = "A".repeat(43)

    @Test
    fun an_endpoint_builds_an_https_base_url_from_host_and_port() {
        assertEquals("https://192.168.1.20:7443", ServerEndpoint("192.168.1.20", 7443, pin).baseUrl)
        assertEquals("https://[fe80::1]:1", ServerEndpoint("[fe80::1]", 1, pin).baseUrl)
    }

    @Test
    fun an_endpoint_port_must_be_in_1_to_65535_and_nothing_else_is_checked() {
        ServerEndpoint("h", 1, pin)
        ServerEndpoint("h", 65535, pin)
        assertFailsWith<IllegalArgumentException> { ServerEndpoint("h", 0, pin) }
        assertFailsWith<IllegalArgumentException> { ServerEndpoint("h", 65536, pin) }
        // Host and pin are not validated here (a bad pin fails later, in PinnedTrust).
        ServerEndpoint("", 1, "short")
    }

    @Test
    fun a_host_port_must_be_in_range_too() {
        assertFailsWith<IllegalArgumentException> { HostPort("h", 0) }
        assertFailsWith<IllegalArgumentException> { HostPort("h", -1) }
    }

    @Test
    fun the_messages_of_the_lan_exceptions_are_fixed() {
        val cause = RuntimeException("x")
        assertEquals("this PC's identity is not the one this device was paired with", LanException.PinMismatch(cause).message)
        assertEquals("cannot reach the PC", LanException.Unreachable(cause).message)
        assertEquals("the PC answered 403 (pairing_denied)", LanException.Api(403, "pairing_denied").message)
        assertEquals("m", LanException.Protocol("m").message)
    }

    @Test
    fun only_a_401_is_unauthorized() {
        assertTrue(LanException.Api(401, "anything").isUnauthorized)
        assertFalse(LanException.Api(403, "unauthorized").isUnauthorized)
        assertFalse(LanException.Api(500, "unauthorized").isUnauthorized)
    }

    @Test
    fun the_causes_are_kept() {
        val cause = RuntimeException("x")
        assertEquals(cause, LanException.Unreachable(cause).cause)
        assertEquals(cause, LanException.PinMismatch(cause).cause)
        assertEquals(cause, LanException.Protocol("m", cause).cause)
    }
}
