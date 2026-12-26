package com.akfaiz.cabpilot

import com.akfaiz.cabpilot.core.domain.CredentialRepository
import com.akfaiz.cabpilot.core.domain.DiscoveredServer
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.domain.ServerFinder

/**
 * The Android Keystore does not exist on the JVM, so the credential lives in memory.
 * [failSave] makes the write fail the way a full or broken disk would.
 */
class FakeCredentials(var stored: PairedServer? = null) : CredentialRepository {
    var failSave = false
    var saves = 0
        private set
    var clears = 0
        private set

    override fun load(): PairedServer? = stored

    override fun save(server: PairedServer) {
        check(!failSave) { "could not store the pairing" }
        saves++
        stored = server
    }

    override fun clear() {
        clears++
        stored = null
    }
}

/** A finder that answers at once with what it was told, or nothing. */
class FakeFinder(var found: List<DiscoveredServer> = emptyList()) : ServerFinder {
    var asked = 0
        private set

    override suspend fun find(serverId: String, timeoutMs: Long): List<DiscoveredServer> {
        asked++
        return found
    }
}

/** A PC whose stream says [events] and then stays open. Everything else is unused. */
class StreamingLanApi(private val events: List<com.akfaiz.cabpilot.core.domain.StreamEvent>) : com.akfaiz.cabpilot.core.domain.LanApi {
    override fun stream(
        token: String,
        outgoing: kotlinx.coroutines.channels.ReceiveChannel<com.akfaiz.cabpilot.core.domain.ControlsInput>?,
    ): kotlinx.coroutines.flow.Flow<com.akfaiz.cabpilot.core.domain.StreamEvent> =
        kotlinx.coroutines.flow.flow {
            events.forEach { emit(it) }
            kotlinx.coroutines.awaitCancellation()
        }

    override suspend fun serverInfo() = error("unused")
    override suspend fun pair(secret: String, deviceName: String) = error("unused")
    override suspend fun refresh(token: String) = error("unused")
    override suspend fun gameStatus(token: String) = error("unused")
    override suspend fun snapshot(token: String) = error("unused")
    override suspend fun route(token: String) = error("unused")
    override suspend fun setDestination(token: String, x: Double, z: Double, label: String?) = error("unused")
    override suspend fun setNavigationMode(token: String, mode: com.akfaiz.cabpilot.core.domain.NavigationMode) = error("unused")
    override suspend fun searchPlaces(token: String, query: String) = error("unused")
    override suspend fun clearDestination(token: String) = error("unused")
    override suspend fun addVia(token: String, via: com.akfaiz.cabpilot.core.domain.AddVia) = error("unused")
    override suspend fun removeVia(token: String, id: Long) = error("unused")
    override suspend fun leadByCheckpoints(token: String) = error("unused")
    override suspend fun nearbyStops(token: String, kind: com.akfaiz.cabpilot.core.domain.StopKind) = error("unused")
    override suspend fun whereIs(token: String, x: Double, z: Double) = error("unused")
    override suspend fun wayTo(token: String, x: Double, z: Double) = error("unused")
    override suspend fun maps(token: String) = error("unused")
    override suspend fun mapManifest(token: String, id: String) = error("unused")
    override suspend fun downloadMap(
        token: String,
        manifest: com.akfaiz.cabpilot.core.domain.VectorManifest,
        directory: java.io.File,
        progress: (Long, Long) -> Unit,
    ) = error("unused")
}
