package com.akfaiz.cabpilot.connection

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import androidx.annotation.RequiresApi
import com.akfaiz.cabpilot.core.domain.DiscoveredServer
import com.akfaiz.cabpilot.core.domain.Discovery
import com.akfaiz.cabpilot.core.domain.ServerFinder
import java.net.Inet4Address
import java.util.concurrent.Executor
import kotlinx.coroutines.channels.ProducerScope
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Finds CabPilot PCs with Android's own mDNS client. Only PCs that announce `_cabpilot._tcp` with
 * a valid `v=1` and `id` count; what the caller does with them is decided by `EndpointSelector`
 * (right id, private address, and the key pin is still checked on connect).
 *
 * Android 17 needs the local network permission for this, like for any LAN traffic. The caller
 * only runs it after that permission is granted.
 */
class NsdServerFinder(context: Context) : ServerFinder {
    private val manager = context.applicationContext.getSystemService(NsdManager::class.java)

    override suspend fun find(serverId: String, timeoutMs: Long): List<DiscoveredServer> {
        val seen = LinkedHashMap<String, DiscoveredServer>()
        withTimeoutOrNull(timeoutMs) {
            events().onEach { seen[it.serverId] = it }.first { it.serverId == serverId }
        }
        return seen.values.toList()
    }

    private fun events(): Flow<DiscoveredServer> = callbackFlow {
        val resolver = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            CallbackResolver(manager, this)
        } else {
            QueueResolver(manager, this)
        }
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) = Unit
            override fun onServiceFound(serviceInfo: NsdServiceInfo) = resolver.resolve(serviceInfo)
            override fun onServiceLost(serviceInfo: NsdServiceInfo) = Unit
            override fun onDiscoveryStopped(serviceType: String) = Unit
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                close()
            }
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
        }
        manager.discoverServices(Discovery.SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        awaitClose {
            ignoringFailure { manager.stopServiceDiscovery(listener) }
            resolver.close()
        }
    }
}

private interface Resolver {
    fun resolve(info: NsdServiceInfo)
    fun close()
}

/** TXT records as text. Records without a value are dropped. */
private fun NsdServiceInfo.txt(): Map<String, String> =
    attributes.mapNotNull { (key, value) -> value?.let { key to it.decodeToString() } }.toMap()

private fun NsdServiceInfo.toServer(addresses: List<String>): DiscoveredServer? {
    val id = Discovery.serverIdFromTxt(txt()) ?: return null
    val host = addresses.firstOrNull { Discovery.isPrivateIpv4(it) } ?: return null
    if (port !in 1..65535) return null
    return DiscoveredServer(serviceName, id, host, port)
}

/** Stopping something that may already be stopped must never crash the caller. */
private inline fun ignoringFailure(action: () -> Unit) {
    try {
        action()
    } catch (_: RuntimeException) {
        // already stopped or unregistered
    }
}

/** Android 14 and later: a callback per service that reports address and records as they arrive. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
private class CallbackResolver(
    private val manager: NsdManager,
    private val out: ProducerScope<DiscoveredServer>,
) : Resolver {
    private val callbacks = mutableListOf<NsdManager.ServiceInfoCallback>()
    private val direct = Executor { it.run() }

    override fun resolve(info: NsdServiceInfo) {
        val callback = object : NsdManager.ServiceInfoCallback {
            override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) = Unit
            override fun onServiceUpdated(serviceInfo: NsdServiceInfo) {
                val addresses = serviceInfo.hostAddresses.filterIsInstance<Inet4Address>().mapNotNull { it.hostAddress }
                serviceInfo.toServer(addresses)?.let { out.trySend(it) }
            }
            override fun onServiceLost() = Unit
            override fun onServiceInfoCallbackUnregistered() = Unit
        }
        synchronized(callbacks) { callbacks += callback }
        manager.registerServiceInfoCallback(info, direct, callback)
    }

    override fun close() {
        val all = synchronized(callbacks) { callbacks.toList().also { callbacks.clear() } }
        all.forEach { ignoringFailure { manager.unregisterServiceInfoCallback(it) } }
    }
}

/**
 * Android 8 to 13: `resolveService`, which allows one resolution at a time, so services found
 * meanwhile wait in a queue.
 */
@Suppress("DEPRECATION") // resolveService is the only resolver before Android 14
private class QueueResolver(
    private val manager: NsdManager,
    private val out: ProducerScope<DiscoveredServer>,
) : Resolver {
    private val waiting = ArrayDeque<NsdServiceInfo>()
    private var busy = false
    private var closed = false

    override fun resolve(info: NsdServiceInfo) {
        synchronized(waiting) { waiting.addLast(info) }
        next()
    }

    private fun next() {
        val info = synchronized(waiting) {
            if (busy || closed) return
            val head = waiting.removeFirstOrNull() ?: return
            busy = true
            head
        }
        val finish = {
            synchronized(waiting) { busy = false }
            next()
        }
        try {
            manager.resolveService(
                info,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = finish()
                    override fun onServiceResolved(serviceInfo: NsdServiceInfo) {
                        val address = (serviceInfo.host as? Inet4Address)?.hostAddress
                        if (address != null) serviceInfo.toServer(listOf(address))?.let { out.trySend(it) }
                        finish()
                    }
                },
            )
        } catch (_: RuntimeException) {
            finish()
        }
    }

    override fun close() {
        synchronized(waiting) {
            closed = true
            waiting.clear()
        }
    }
}
