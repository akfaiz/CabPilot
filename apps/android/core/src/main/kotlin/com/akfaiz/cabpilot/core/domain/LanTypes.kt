package com.akfaiz.cabpilot.core.domain

/** Where a paired server is, and the one public key it is allowed to have. */
data class ServerEndpoint(val host: String, val port: Int, val pin: String) {
    init {
        require(port in 1..65535) { "port out of range" }
    }

    internal val baseUrl: String get() = "https://$host:$port"
}

/** The device has no room for a map package. */
class NotEnoughSpaceException(message: String) : java.io.IOException(message)

/** Everything that can go wrong talking to the PC, in terms the UI can act on. */
sealed class LanException(message: String, cause: Throwable? = null) : Exception(message, cause) {
    /** The server presented a different key than the one this device was paired with. Never retry silently. */
    class PinMismatch(cause: Throwable) : LanException("this PC's identity is not the one this device was paired with", cause)

    /** No answer: wrong address, PC off, other network, firewall. Worth retrying. */
    class Unreachable(cause: Throwable) : LanException("cannot reach the PC", cause)

    /** The server answered with an error. [code] is a stable value from [ErrorCode]; unknown codes are generic failures. */
    class Api(val status: Int, val code: String) : LanException("the PC answered $status ($code)") {
        val isUnauthorized get() = status == 401
    }

    /** The server's answer did not look like LAN API v1. */
    class Protocol(message: String, cause: Throwable? = null) : LanException(message, cause)
}
