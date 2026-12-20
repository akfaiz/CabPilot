package com.akfaiz.cabpilot.core.data

import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Base64
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager
import com.akfaiz.cabpilot.core.domain.PairingLink

/** The certificate did not have the public key this server was paired with. */
class PinMismatchException(val expected: String, val actual: String) :
    CertificateException("the server's public key is not the one this device was paired with")

/**
 * Trust by public key, not by certificate authority: the server's self-signed certificate is
 * accepted if and only if the SHA-256 of its SubjectPublicKeyInfo equals [pin]. One instance
 * belongs to one server; nothing else is trusted, and there is no fallback.
 */
class PinnedTrust(private val pin: String) {
    init {
        require(pin.length == PairingLink.PIN_LENGTH) { "a pin is 43 base64url characters" }
    }

    val trustManager: X509TrustManager = object : X509TrustManager {
        override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {
            throw CertificateException("this device does not accept client certificates")
        }

        override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
            val leaf = chain?.firstOrNull() ?: throw CertificateException("the server sent no certificate")
            val actual = pinOf(leaf)
            // Constant time: the pin is public, but there is no reason to leak a prefix match.
            if (!MessageDigest.isEqual(actual.toByteArray(), pin.toByteArray())) throw PinMismatchException(pin, actual)
        }

        // Nothing is accepted from a certificate authority, so no issuers are advertised.
        override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    }

    /**
     * Not a trust-all verifier. The server's certificate names are meaningless (pinning replaces
     * them), so this checks the one thing that matters again: the key the session actually used.
     */
    val hostnameVerifier = HostnameVerifier { _, session ->
        try {
            val leaf = session.peerCertificates.firstOrNull() as? X509Certificate
            leaf != null && MessageDigest.isEqual(pinOf(leaf).toByteArray(), pin.toByteArray())
        } catch (_: Exception) {
            false
        }
    }

    val sslSocketFactory: SSLSocketFactory by lazy {
        // "TLS" picks the best protocol the platform supports (1.3 where available, else 1.2).
        SSLContext.getInstance("TLS").apply { init(null, arrayOf(trustManager), SecureRandom()) }.socketFactory
    }

    companion object {
        /** SHA-256 of the DER SubjectPublicKeyInfo, base64url without padding. */
        fun pinOf(certificate: X509Certificate): String = pinOfPublicKey(certificate.publicKey.encoded)

        fun pinOfPublicKey(subjectPublicKeyInfo: ByteArray): String =
            Base64.getUrlEncoder().withoutPadding().encodeToString(MessageDigest.getInstance("SHA-256").digest(subjectPublicKeyInfo))
    }
}
