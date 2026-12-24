package com.akfaiz.cabpilot.core.domain

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The PC this device is paired with, in one place for everything that talks to it. The credential is read once
 * from [store]; after that this is the truth, and every change reaches [store] first.
 */
class PairedSession(private val store: CredentialRepository) {
    private val _server = MutableStateFlow(store.load())
    val server: StateFlow<PairedServer?> = _server.asStateFlow()

    /** Pair with [server]. Throws, and changes nothing, if the credential cannot be stored. */
    fun pair(server: PairedServer) {
        store.save(server)
        _server.value = server
    }

    /** The PC answered at a new address: keep it. Throws, and changes nothing, if it cannot be stored. */
    fun moved(server: PairedServer) = pair(server)

    /** The PC gave this device a new token: keep it. Throws, and changes nothing, if it cannot be stored. */
    fun renewed(server: PairedServer) = pair(server)

    /** Forget this PC on this device. */
    fun forget() {
        store.clear()
        _server.value = null
    }
}
