package com.akfaiz.cabpilot.core

import mockwebserver3.MockWebServer
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import com.akfaiz.cabpilot.core.data.PinnedTrust
import com.akfaiz.cabpilot.core.domain.PairingLink
import com.akfaiz.cabpilot.core.domain.ServerEndpoint

/**
 * A local HTTPS server with a throwaway self-signed certificate, the way the PC presents
 * itself: [pin] is the SHA-256 of that certificate's public key, exactly what a pairing link carries.
 * Nothing here is a real credential; the key pair exists for the life of one test.
 */
class PinnedTestServer : AutoCloseable {
    val held: HeldCertificate = HeldCertificate.Builder()
        .commonName("cabpilot-characterization")
        .addSubjectAlternativeName("localhost")
        .build()
    val server = MockWebServer().apply {
        useHttps(HandshakeCertificates.Builder().heldCertificate(held).build().sslSocketFactory())
        start()
    }
    val pin: String = PinnedTrust.pinOf(held.certificate)
    // An address literal, like a real pairing link: "localhost" may resolve to several addresses, and a pin mismatch on
    // one followed by "connection refused" on the next is then reported as Unreachable.
    val host: String = "127.0.0.1"
    val port: Int get() = server.port
    val endpoint: ServerEndpoint get() = ServerEndpoint(host, port, pin)

    /** A pin that is well formed but belongs to nobody. */
    val wrongPin: String = "A".repeat(PairingLink.PIN_LENGTH)

    override fun close() = server.close()
}
