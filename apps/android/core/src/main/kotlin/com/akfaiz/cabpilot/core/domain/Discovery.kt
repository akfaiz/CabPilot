package com.akfaiz.cabpilot.core.domain

/**
 * How a CabPilot PC announces itself on the local network (DNS-SD over mDNS), and how this app
 * uses that to find a PC it is already paired with after the PC's address changed.
 *
 * **An announcement is a hint, never trust.** Anyone on the network can announce any id. It only
 * tells the app *where* to try; the app still connects with the key pin saved at pairing, so an
 * impostor fails the TLS handshake before any token is sent. Discovery never carries a secret.
 */
object Discovery {
    const val SERVICE_TYPE = "_cabpilot._tcp."
    const val TXT_VERSION_KEY = "v"
    const val TXT_VERSION = "1"
    const val TXT_SERVER_ID_KEY = "id"
    private const val SERVER_ID_LENGTH = 32

    /**
     * The server id in one announcement's TXT records, or null if it is not a valid CabPilot
     * announcement (no `v=1`, or no well-formed `id`). Unknown extra keys are ignored. Must agree
     * with the Rust `server_id_from_txt`; both are tested against `discovery-records.json`.
     */
    fun serverIdFromTxt(records: Map<String, String>): String? {
        if (records[TXT_VERSION_KEY] != TXT_VERSION) return null
        val id = records[TXT_SERVER_ID_KEY] ?: return null
        val wellFormed = id.length == SERVER_ID_LENGTH && id.all { it in '0'..'9' || it in 'a'..'f' }
        return id.takeIf { wellFormed }
    }

    /**
     * True for a dotted-quad IPv4 address in a private range (10/8, 172.16/12, 192.168/16). The PC
     * serves only on such addresses, so anything else in an announcement is ignored: it cannot be
     * the PC, and it must never steer the app to a public host.
     */
    fun isPrivateIpv4(host: String): Boolean {
        val parts = host.split('.')
        if (parts.size != 4) return false
        val octets = parts.map { part ->
            val valid = part.isNotEmpty() && part.length <= 3 && part.all { it in '0'..'9' } &&
                (part.length == 1 || part[0] != '0')
            if (!valid) return false
            part.toInt().takeIf { it in 0..255 } ?: return false
        }
        return octets[0] == 10 ||
            (octets[0] == 172 && octets[1] in 16..31) ||
            (octets[0] == 192 && octets[1] == 168)
    }
}

/** An address a PC can be reached at. */
data class HostPort(val host: String, val port: Int) {
    init {
        require(port in 1..65535) { "port out of range" }
    }
}

/** A CabPilot PC seen on the network. */
data class DiscoveredServer(val name: String, val serverId: String, val host: String, val port: Int)

/**
 * Looks for CabPilot PCs on the local network. The Android app implements it with `NsdManager`.
 * Returns early once the PC with [serverId] is seen, otherwise after [timeoutMs] with whatever was seen.
 */
fun interface ServerFinder {
    suspend fun find(serverId: String, timeoutMs: Long): List<DiscoveredServer>
}

/**
 * Decides which addresses to try for one paired PC. It starts with the address saved at pairing,
 * learns a newer one from discovery, and gives back the new address to save only after a pinned
 * connection to it worked.
 */
class EndpointSelector(private val serverId: String, stored: HostPort) {
    private var stored: HostPort = stored
    private var discovered: HostPort? = null

    /**
     * Take what discovery found. Only an announcement with this PC's id on a private address
     * counts. Returns true if there is a new address to try.
     */
    fun offer(found: Collection<DiscoveredServer>): Boolean {
        val candidates = found
            .filter { it.serverId == serverId && Discovery.isPrivateIpv4(it.host) }
            .map { HostPort(it.host, it.port) }
            .filter { it != stored }
        if (candidates.isEmpty()) return false
        // Keep the address that is already being tried when it is still announced.
        val next = if (discovered in candidates) discovered else candidates.first()
        if (next == discovered) return false
        discovered = next
        return true
    }

    /** The addresses to try, in order: the one discovery found, then the one saved at pairing. */
    fun candidates(): List<HostPort> = listOfNotNull(discovered, stored)

    /**
     * A pinned connection to [endpoint] worked. Returns the address to save if it is not the saved
     * one, once; null if nothing needs saving.
     */
    fun connected(endpoint: HostPort): HostPort? {
        if (endpoint == stored) {
            discovered = null
            return null
        }
        stored = endpoint
        discovered = null
        return endpoint
    }
}
