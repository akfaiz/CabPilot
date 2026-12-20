package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.domain.PairingLink

/**
 * Records what [PairingLink.parse] does today, quirks included, so the refactor
 * can prove it did not change it. It sits beside the shared Rust fixtures (FixtureTests.kt), not instead of them.
 * The values are made-up test data, not credentials.
 */
class PairingLinkCharacterizationTest {
    private val id = "0123456789abcdef0123456789abcdef"
    private val pin = "A".repeat(43)
    private val secret = "test-only_secret"

    private fun link(
        v: String? = "1",
        id: String? = this.id,
        host: String? = "192.168.1.20",
        port: String? = "7443",
        fp: String? = pin,
        s: String? = secret,
        extra: String = "",
    ): String {
        val parts = listOfNotNull(
            v?.let { "v=$it" }, id?.let { "id=$it" }, host?.let { "host=$it" },
            port?.let { "port=$it" }, fp?.let { "fp=$it" }, s?.let { "s=$it" },
        )
        return "cabpilot://pair?" + parts.joinToString("&") + extra
    }

    private fun codeOf(text: String): String = assertFailsWith<PairingLink.Error>(text) { PairingLink.parse(text) }.code

    @Test
    fun a_well_formed_link_gives_its_six_fields() {
        val parsed = PairingLink.parse(link())
        assertEquals(id, parsed.serverId)
        assertEquals("192.168.1.20", parsed.host)
        assertEquals(7443, parsed.port)
        assertEquals(pin, parsed.pin)
        assertEquals(secret, parsed.secret)
    }

    @Test
    fun the_order_of_the_fields_does_not_matter() {
        val shuffled = "cabpilot://pair?s=$secret&fp=$pin&port=7443&host=192.168.1.20&id=$id&v=1"
        assertEquals(PairingLink.parse(link()).serverId, PairingLink.parse(shuffled).serverId)
    }

    @Test
    fun fields_it_does_not_know_are_ignored_even_when_repeated() {
        val parsed = PairingLink.parse(link(extra = "&future=1&future=2&x="))
        assertEquals(id, parsed.serverId)
    }

    @Test
    fun an_unknown_field_without_an_equals_sign_still_fails_the_whole_link() {
        assertEquals("Invalid:query", codeOf(link(extra = "&junk")))
    }

    @Test
    fun an_empty_query_fails_as_invalid_query_not_as_missing_fields() {
        assertEquals("Invalid:query", codeOf("cabpilot://pair?"))
    }

    @Test
    fun a_trailing_ampersand_fails_as_invalid_query() {
        assertEquals("Invalid:query", codeOf(link() + "&"))
    }

    @Test
    fun a_known_field_given_twice_is_a_duplicate_named_after_the_field() {
        assertEquals("Duplicate:host", codeOf(link(extra = "&host=10.0.0.1")))
        assertEquals("Duplicate:v", codeOf(link(extra = "&v=1")))
    }

    @Test
    fun the_prefix_is_matched_exactly_and_nothing_is_trimmed() {
        assertEquals("NotAPairingLink", codeOf(""))
        assertEquals("NotAPairingLink", codeOf(" " + link()))
        assertEquals("NotAPairingLink", codeOf("CABPILOT://pair?v=1"))
        assertEquals("NotAPairingLink", codeOf("cabpilot://pair"))
        assertEquals("NotAPairingLink", codeOf("https://example.com/?v=1"))
    }

    @Test
    fun a_trailing_newline_makes_the_last_value_invalid() {
        // The view model trims before parsing; the parser itself does not.
        assertEquals("Invalid:s", codeOf(link() + "\n"))
    }

    @Test
    fun errors_are_reported_in_a_fixed_order() {
        // Version first, then each missing field in the order id, host, port, fp, s.
        assertEquals("Missing:v", codeOf(link(v = null, id = null)))
        assertEquals("UnsupportedVersion", codeOf(link(v = "2", id = null)))
        assertEquals("Missing:id", codeOf(link(id = null, host = null)))
        assertEquals("Missing:host", codeOf(link(host = null, port = null)))
        assertEquals("Missing:port", codeOf(link(port = null, fp = null)))
        assertEquals("Missing:fp", codeOf(link(fp = null, s = null)))
        assertEquals("Missing:s", codeOf(link(s = null)))
    }

    @Test
    fun a_badly_written_port_is_reported_before_a_missing_fingerprint_or_secret() {
        assertEquals("Invalid:port", codeOf(link(port = "abc", fp = null, s = null)))
    }

    @Test
    fun a_missing_field_is_reported_before_a_bad_value_of_an_earlier_field() {
        // id is malformed but fp is missing: Missing wins, because values are checked after every field was read.
        assertEquals("Missing:fp", codeOf(link(id = "short", fp = null)))
    }

    @Test
    fun bad_values_are_reported_in_the_order_id_host_port_fp_s() {
        assertEquals("Invalid:id", codeOf(link(id = "short", host = "bad host")))
        assertEquals("Invalid:host", codeOf(link(host = "bad host", port = "0")))
        assertEquals("Invalid:port", codeOf(link(port = "0", fp = "x")))
        assertEquals("Invalid:fp", codeOf(link(fp = "x", s = "bad secret!")))
        assertEquals("Invalid:s", codeOf(link(s = "bad secret!")))
    }

    @Test
    fun the_version_must_be_exactly_1() {
        for (v in listOf("2", "0", "01", "1.0", "")) assertEquals("UnsupportedVersion", codeOf(link(v = v)), v)
    }

    @Test
    fun the_server_id_is_32_lowercase_hex_digits() {
        assertEquals("Invalid:id", codeOf(link(id = id.uppercase())))
        assertEquals("Invalid:id", codeOf(link(id = id.dropLast(1))))
        assertEquals("Invalid:id", codeOf(link(id = id + "0")))
        assertEquals("Invalid:id", codeOf(link(id = "g" + id.drop(1))))
        assertEquals("Invalid:id", codeOf(link(id = "")))
    }

    @Test
    fun the_port_is_one_to_five_digits_between_1_and_65535_and_leading_zeros_are_allowed() {
        assertEquals(1, PairingLink.parse(link(port = "1")).port)
        assertEquals(65535, PairingLink.parse(link(port = "65535")).port)
        assertEquals(80, PairingLink.parse(link(port = "00080")).port)
        for (bad in listOf("0", "00000", "65536", "99999", "100000", "000080", "-1", "+80", "8 0", "80.0", "")) {
            assertEquals("Invalid:port", codeOf(link(port = bad)), "port '$bad'")
        }
    }

    @Test
    fun the_host_accepts_a_loose_character_set_and_is_not_checked_further() {
        // Characters only: letters, digits and . - : [ ] %. No structure is enforced, so none of these are rejected.
        for (host in listOf("192.168.1.20", "pc-name.local", "[fe80::1%25eth0]", "::1", "...", "-", "%", "999.999.999.999", "a".repeat(253))) {
            assertEquals(host, PairingLink.parse(link(host = host)).host, host)
        }
        for (bad in listOf("", "a".repeat(254), "pc name", "pc_name", "pc/name", "pc@name", "münchen", "a,b")) {
            assertEquals("Invalid:host", codeOf(link(host = bad)), "host '$bad'")
        }
    }

    @Test
    fun the_fingerprint_is_43_base64url_characters_and_the_pad_character_is_not_one() {
        assertEquals("Invalid:fp", codeOf(link(fp = "A".repeat(42))))
        assertEquals("Invalid:fp", codeOf(link(fp = "A".repeat(44))))
        assertEquals("Invalid:fp", codeOf(link(fp = "A".repeat(42) + "=")))
        assertEquals("Invalid:fp", codeOf(link(fp = "A".repeat(42) + "+")))
        assertEquals(("-_" + "Az09".repeat(10) + "-").length, 43)
        PairingLink.parse(link(fp = "-_" + "Az09".repeat(10) + "-"))
    }

    @Test
    fun the_secret_is_one_to_128_base64url_characters() {
        PairingLink.parse(link(s = "a".repeat(128)))
        assertEquals("Invalid:s", codeOf(link(s = "a".repeat(129))))
        assertEquals("Invalid:s", codeOf(link(s = "")))
        assertEquals("Invalid:s", codeOf(link(s = "a=b")))
        assertEquals("Invalid:s", codeOf(link(s = "a%20b")))
    }

    @Test
    fun a_value_containing_an_equals_sign_keeps_everything_after_the_first_one() {
        // "s=a=b": the key is "s", the value "a=b", which then fails the character check.
        assertEquals("Invalid:s", codeOf(link(s = "x=y")))
    }

    @Test
    fun no_percent_decoding_happens_so_an_encoded_character_is_just_an_invalid_one() {
        assertEquals("Invalid:id", codeOf(link(id = id.dropLast(2) + "%61")))
    }

    @Test
    fun toString_redacts_only_the_secret_and_shows_the_pin_and_host() {
        val text = PairingLink.parse(link()).toString()
        assertTrue(!text.contains(secret))
        assertTrue(text.contains("secret=<redacted>"))
        assertTrue(text.contains(pin))
        assertTrue(text.contains("192.168.1.20"))
    }

    @Test
    fun withHost_replaces_only_the_host_and_applies_the_same_host_rule() {
        val original = PairingLink.parse(link())
        val moved = original.withHost("10.0.2.2")
        assertEquals("10.0.2.2", moved.host)
        assertEquals(original.port, moved.port)
        assertEquals(original.pin, moved.pin)
        assertEquals(original.secret, moved.secret)
        assertEquals(original.serverId, moved.serverId)
        assertEquals("192.168.1.20", original.host)
        assertEquals("Invalid:host", assertFailsWith<PairingLink.Error> { original.withHost("bad host") }.code)
        assertEquals("Invalid:host", assertFailsWith<PairingLink.Error> { original.withHost("") }.code)
    }

    @Test
    fun the_error_message_is_its_code() {
        assertEquals("Missing:v", PairingLink.Error("Missing:v").message)
    }
}
