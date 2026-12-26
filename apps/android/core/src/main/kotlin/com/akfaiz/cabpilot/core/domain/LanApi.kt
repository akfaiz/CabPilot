package com.akfaiz.cabpilot.core.domain

import java.io.File
import kotlinx.coroutines.channels.ReceiveChannel
import kotlinx.coroutines.flow.Flow

/** What a device asks of one CabPilot PC over LAN API v1. [LanClient] is the real one. */
interface LanApi {
    suspend fun serverInfo(): ServerInfo

    /** Redeem the QR code's one-use [secret]. Returns after the administrator approved this device. */
    suspend fun pair(secret: String, deviceName: String): Credential

    suspend fun refresh(token: String): Credential

    suspend fun gameStatus(token: String): GameStatusReport

    suspend fun snapshot(token: String): TelemetrySnapshot

    suspend fun route(token: String): RouteUpdate

    suspend fun setDestination(token: String, x: Double, z: Double, label: String? = null)

    /** What routes should be from now on, for every device of the PC. */
    suspend fun setNavigationMode(token: String, mode: NavigationMode)

    /** The cities and companies of the running map called [query], best first. */
    suspend fun searchPlaces(token: String, query: String): List<FoundPlace>

    suspend fun clearDestination(token: String)

    /** Stop at a place before the destination, after the stops already there. */
    suspend fun addVia(token: String, via: AddVia)

    /** Leave out the stop [id]; no error when it is already gone. */
    suspend fun removeVia(token: String, id: Long)

    /** Lead by the checkpoints of the in-game map, as the game's newest save has them. */
    suspend fun leadByCheckpoints(token: String): GameCheckpoints

    /** The stops of [kind] that are quickest to reach, the quickest first. Leads nowhere. */
    suspend fun nearbyStops(token: String, kind: StopKind): List<FoundStop>

    /** The city nearest to a point of the map and its country. Leads nowhere. */
    suspend fun whereIs(token: String, x: Double, z: Double): Whereabouts

    /** How far a point of the map is from the truck by road and by ferry or train. Leads nowhere. */
    suspend fun wayTo(token: String, x: Double, z: Double): Way

    suspend fun maps(token: String): List<AvailableMap>

    suspend fun mapManifest(token: String, id: String): VectorManifest

    suspend fun downloadMap(
        token: String,
        manifest: VectorManifest,
        directory: File,
        progress: (Long, Long) -> Unit = { _, _ -> },
    ): File

    /** What the PC tells as it happens. While it is listened to, the PC is sent what comes from [outgoing], in that order. */
    fun stream(token: String, outgoing: ReceiveChannel<ControlsInput>? = null): Flow<StreamEvent>
}

/** Makes the client for one PC address; every connection is pinned to the endpoint's key. */
fun interface LanApiFactory {
    fun create(endpoint: ServerEndpoint): LanApi
}
