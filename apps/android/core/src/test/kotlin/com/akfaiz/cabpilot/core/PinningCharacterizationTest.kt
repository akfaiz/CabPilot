package com.akfaiz.cabpilot.core

import java.lang.reflect.Proxy
import java.security.cert.Certificate
import java.security.cert.X509Certificate
import javax.net.ssl.SSLPeerUnverifiedException
import javax.net.ssl.SSLSession
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import okhttp3.tls.HeldCertificate
import com.akfaiz.cabpilot.core.data.PinMismatchException
import com.akfaiz.cabpilot.core.data.PinnedTrust
import com.akfaiz.cabpilot.core.domain.PairingLink

/** Behaviour of [PinnedTrust] not covered by the shared certificate fixture. */
class PinningCharacterizationTest {
    private val held = HeldCertificate.Builder().commonName("char-test").build()
    private val certificate: X509Certificate = held.certificate
    private val pin = PinnedTrust.pinOf(certificate)

    private fun session(peers: () -> Array<Certificate>): SSLSession =
        Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SSLSession::class.java)) { _, method, _ ->
            if (method.name == "getPeerCertificates") peers() else error("unexpected ${method.name}")
        } as SSLSession

    @Test
    fun the_pin_is_the_unpadded_base64url_sha256_of_the_public_key() {
        // SHA-256 of zero bytes, base64url, no padding.
        assertEquals("47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU", PinnedTrust.pinOfPublicKey(ByteArray(0)))
        assertEquals(PairingLink.PIN_LENGTH, pin.length)
        assertFalse(pin.contains("=") || pin.contains("+") || pin.contains("/"))
    }

    @Test
    fun the_pin_ignores_everything_but_the_public_key() {
        val reissued = HeldCertificate.Builder().commonName("another name").keyPair(held.keyPair).build()
        assertEquals(pin, PinnedTrust.pinOf(reissued.certificate))
    }

    @Test
    fun a_pin_must_be_exactly_43_characters_but_is_not_checked_for_alphabet() {
        assertFailsWith<IllegalArgumentException> { PinnedTrust("A".repeat(42)) }
        assertFailsWith<IllegalArgumentException> { PinnedTrust("A".repeat(44)) }
        PinnedTrust("!".repeat(43)) // accepted: it can simply never match
    }

    @Test
    fun the_chain_is_not_validated_only_its_first_certificate_is_compared() {
        val other = HeldCertificate.Builder().commonName("other").build().certificate
        PinnedTrust(pin).trustManager.checkServerTrusted(arrayOf(certificate, other), "RSA")
        assertFailsWith<PinMismatchException> {
            PinnedTrust(pin).trustManager.checkServerTrusted(arrayOf(other, certificate), "RSA")
        }
    }

    @Test
    fun the_auth_type_is_ignored() {
        PinnedTrust(pin).trustManager.checkServerTrusted(arrayOf(certificate), null)
        PinnedTrust(pin).trustManager.checkServerTrusted(arrayOf(certificate), "anything")
    }

    @Test
    fun a_mismatch_reports_both_pins_and_is_a_certificate_exception() {
        val wrong = "B".repeat(43)
        val error = assertFailsWith<PinMismatchException> { PinnedTrust(wrong).trustManager.checkServerTrusted(arrayOf(certificate), "x") }
        assertEquals(wrong, error.expected)
        assertEquals(pin, error.actual)
        assertIs<java.security.cert.CertificateException>(error)
    }

    @Test
    fun the_hostname_verifier_ignores_the_host_name_and_checks_the_session_key() {
        val verifier = PinnedTrust(pin).hostnameVerifier
        assertTrue(verifier.verify("any.host.example", session { arrayOf(certificate) }))
        assertTrue(verifier.verify("", session { arrayOf(certificate) }))
        val other = HeldCertificate.Builder().build().certificate
        assertFalse(verifier.verify("localhost", session { arrayOf(other) }))
    }

    @Test
    fun the_hostname_verifier_says_no_for_an_empty_session_or_any_failure() {
        val verifier = PinnedTrust(pin).hostnameVerifier
        assertFalse(verifier.verify("h", session { emptyArray() }))
        assertFalse(verifier.verify("h", session { throw SSLPeerUnverifiedException("none") }))
        assertFalse(verifier.verify("h", session { throw IllegalStateException("boom") }))
    }

    @Test
    fun the_socket_factory_is_built_once_per_instance() {
        val trust = PinnedTrust(pin)
        assertNotNull(trust.sslSocketFactory)
        assertSame(trust.sslSocketFactory, trust.sslSocketFactory)
    }
}
