package com.akfaiz.cabpilot.core.domain

/**
 * The link in the pairing QR code:
 * `cabpilot://pair?v=1&id=<serverId>&host=<address>&port=<port>&fp=<pin>&s=<secret>`.
 *
 * Accepts and rejects exactly what the Rust parser does (docs/protocol/fixtures/pairing-links.json).
 * The link holds a one-use secret for two minutes: never log it.
 */
class PairingLink private constructor(
    val serverId: String,
    val host: String,
    val port: Int,
    /** SHA-256 of the server's SubjectPublicKeyInfo, base64url without padding. */
    val pin: String,
    val secret: String,
) {
    override fun toString() = "PairingLink(serverId=$serverId, host=$host, port=$port, pin=$pin, secret=<redacted>)"

    /** The same link with another host, for example the emulator's route to the PC. */
    fun withHost(newHost: String): PairingLink {
        if (!isHost(newHost)) throw Error("Invalid:host")
        return PairingLink(serverId, newHost, port, pin, secret)
    }

    /** Exactly what [parse] reports, as a stable text form shared with the Rust fixtures. */
    class Error(val code: String) : Exception(code)

    companion object {
        const val PIN_LENGTH = 43
        const val SERVER_ID_LENGTH = 32
        private const val PREFIX = "cabpilot://pair?"

        private fun isAsciiAlphanumeric(c: Char) = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9'

        private fun isBase64Url(text: String) =
            text.isNotEmpty() && text.all { isAsciiAlphanumeric(it) || it == '-' || it == '_' }

        private fun isLowerHex(text: String) = text.all { it in '0'..'9' || it in 'a'..'f' }

        internal fun isHost(text: String) =
            text.isNotEmpty() && text.length <= 253 &&
                text.all { isAsciiAlphanumeric(it) || it == '.' || it == '-' || it == ':' || it == '[' || it == ']' || it == '%' }

        private fun parsePort(text: String): Int {
            if (text.isEmpty() || text.length > 5 || !text.all { it in '0'..'9' }) throw Error("Invalid:port")
            val value = text.toInt()
            if (value > 65535) throw Error("Invalid:port")
            return value
        }

        /** @throws Error with the same code the Rust parser gives for the same text. */
        fun parse(text: String): PairingLink {
            if (!text.startsWith(PREFIX)) throw Error("NotAPairingLink")
            val query = text.substring(PREFIX.length)

            val found = HashMap<String, String>()
            for (pair in query.split('&')) {
                val at = pair.indexOf('=')
                if (at < 0) throw Error("Invalid:query")
                val key = pair.substring(0, at)
                if (key !in KNOWN_KEYS) continue // newer links may add fields
                if (found.put(key, pair.substring(at + 1)) != null) throw Error("Duplicate:$key")
            }
            fun need(key: String) = found[key] ?: throw Error("Missing:$key")

            if (need("v") != "1") throw Error("UnsupportedVersion")
            val id = need("id")
            val host = need("host")
            val port = parsePort(need("port"))
            val pin = need("fp")
            val secret = need("s")

            if (id.length != SERVER_ID_LENGTH || !isLowerHex(id)) throw Error("Invalid:id")
            if (!isHost(host)) throw Error("Invalid:host")
            if (port == 0) throw Error("Invalid:port")
            if (pin.length != PIN_LENGTH || !isBase64Url(pin)) throw Error("Invalid:fp")
            if (!isBase64Url(secret) || secret.length > 128) throw Error("Invalid:s")
            return PairingLink(id, host, port, pin, secret)
        }

        private val KNOWN_KEYS = setOf("v", "id", "host", "port", "fp", "s")
    }
}
