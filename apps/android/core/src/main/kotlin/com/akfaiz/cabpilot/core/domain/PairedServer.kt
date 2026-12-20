package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.Serializable

/** One paired PC: where it is, the key it must have, and this device's credential for it. */
@Serializable
data class PairedServer(
    val serverId: String,
    val displayName: String,
    val host: String,
    val port: Int,
    val pin: String,
    val deviceId: String,
    val token: String,
) {
    override fun toString() = "PairedServer(serverId=$serverId, displayName=$displayName, host=$host, port=$port, token=<redacted>)"
}

/**
 * What the screens may know of the paired PC: who it is and where. No key pin and no token, so a screen cannot
 * show, log or pass on a credential. [deviceId] changes with every new credential, which keeps it a good key for
 * "reload when the pairing changed".
 */
data class PairedInfo(
    val serverId: String,
    val displayName: String,
    val host: String,
    val port: Int,
    val deviceId: String,
)

fun PairedServer.info() = PairedInfo(serverId, displayName, host, port, deviceId)
