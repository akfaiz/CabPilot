package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import com.akfaiz.cabpilot.core.domain.DiscoveredServer
import com.akfaiz.cabpilot.core.domain.Discovery
import com.akfaiz.cabpilot.core.domain.EndpointSelector
import com.akfaiz.cabpilot.core.domain.HostPort

class DiscoveryRecordFixtureTest {
    private fun records(case: kotlinx.serialization.json.JsonElement): Map<String, String> =
        case.jsonObject.getValue("txt").jsonObject.mapValues { it.value.jsonPrimitive.content }

    @Test
    fun valid_announcements_give_the_expected_id() {
        val cases = Fixtures.json("discovery-records.json").getValue("valid").jsonArray
        assertTrue(cases.size >= 2)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            assertEquals(case.jsonObject.getValue("serverId").jsonPrimitive.content, Discovery.serverIdFromTxt(records(case)), name)
        }
    }

    @Test
    fun invalid_announcements_are_ignored_exactly_as_in_rust() {
        val cases = Fixtures.json("discovery-records.json").getValue("invalid").jsonArray
        assertTrue(cases.size >= 10)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            assertNull(Discovery.serverIdFromTxt(records(case)), name)
        }
    }
}

class PrivateAddressTest {
    @Test
    fun the_three_private_ranges_are_accepted() {
        for (host in listOf("10.0.0.1", "10.255.255.255", "172.16.0.1", "172.31.255.254", "192.168.0.1", "192.168.255.255")) {
            assertTrue(Discovery.isPrivateIpv4(host), host)
        }
    }

    @Test
    fun everything_else_is_refused() {
        val refused = listOf(
            "8.8.8.8", "172.15.0.1", "172.32.0.1", "192.167.1.1", "169.254.1.1", "127.0.0.1", "0.0.0.0",
            "192.168.1", "192.168.1.1.1", "192.168.1.256", "192.168.01.1", "192.168.1.-1", "192.168.1.", "",
            "fe80::1", "::1", "example.com", "192.168.1.1 ", " 192.168.1.1", "０.0.0.1",
        )
        for (host in refused) assertFalse(Discovery.isPrivateIpv4(host), "'$host'")
    }
}

class EndpointSelectorTest {
    private val id = "0123456789abcdef0123456789abcdef"
    private val stored = HostPort("192.168.1.20", 47890)

    private fun seen(host: String, port: Int = 47890, serverId: String = id) =
        DiscoveredServer("Some PC", serverId, host, port)

    @Test
    fun it_starts_with_the_saved_address_only() {
        assertEquals(listOf(stored), EndpointSelector(id, stored).candidates())
    }

    @Test
    fun a_new_address_for_the_same_pc_is_tried_first_and_the_old_one_stays_as_a_fallback() {
        val selector = EndpointSelector(id, stored)
        assertTrue(selector.offer(listOf(seen("192.168.1.77"))))
        assertEquals(listOf(HostPort("192.168.1.77", 47890), stored), selector.candidates())
    }

    @Test
    fun another_pcs_announcement_is_ignored() {
        val selector = EndpointSelector(id, stored)
        assertFalse(selector.offer(listOf(seen("192.168.1.77", serverId = "ffffffffffffffffffffffffffffffff"))))
        assertEquals(listOf(stored), selector.candidates())
    }

    @Test
    fun an_announcement_on_a_public_or_odd_address_is_ignored_even_with_the_right_id() {
        val selector = EndpointSelector(id, stored)
        assertFalse(selector.offer(listOf(seen("8.8.8.8"), seen("example.com"), seen("169.254.3.3"), seen("fe80::1"))))
        assertEquals(listOf(stored), selector.candidates())
    }

    @Test
    fun the_same_address_again_changes_nothing() {
        val selector = EndpointSelector(id, stored)
        assertFalse(selector.offer(listOf(seen(stored.host, stored.port))))
        assertTrue(selector.offer(listOf(seen("192.168.1.77"))))
        assertFalse(selector.offer(listOf(seen("192.168.1.77"))), "already being tried")
    }

    @Test
    fun a_still_announced_address_is_kept_when_another_appears() {
        val selector = EndpointSelector(id, stored)
        selector.offer(listOf(seen("192.168.1.77")))
        assertFalse(selector.offer(listOf(seen("10.0.0.9"), seen("192.168.1.77"))))
        assertEquals(HostPort("192.168.1.77", 47890), selector.candidates().first())
    }

    @Test
    fun a_new_port_counts_as_a_new_address() {
        val selector = EndpointSelector(id, stored)
        assertTrue(selector.offer(listOf(seen(stored.host, 50000))))
        assertEquals(HostPort(stored.host, 50000), selector.candidates().first())
    }

    @Test
    fun the_new_address_is_saved_only_after_a_connection_worked_and_only_once() {
        val selector = EndpointSelector(id, stored)
        selector.offer(listOf(seen("192.168.1.77")))
        // Nothing is saved while it is only a candidate.
        assertEquals(HostPort("192.168.1.77", 47890), selector.candidates().first())
        val moved = HostPort("192.168.1.77", 47890)
        assertEquals(moved, selector.connected(moved))
        assertNull(selector.connected(moved), "already saved")
        assertEquals(listOf(moved), selector.candidates(), "the old address is no longer a fallback")
    }

    @Test
    fun a_connection_at_the_saved_address_saves_nothing_and_drops_the_candidate() {
        val selector = EndpointSelector(id, stored)
        selector.offer(listOf(seen("192.168.1.77")))
        assertNull(selector.connected(stored))
        assertEquals(listOf(stored), selector.candidates())
    }
}
