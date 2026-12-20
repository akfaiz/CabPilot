package com.akfaiz.cabpilot.core.domain

/**
 * Where the one [PairedServer] of this device is kept. The Android app implements it with the Keystore;
 * tests use memory. An unreadable or damaged record means unpaired: [load] returns null, never plain text.
 */
interface CredentialRepository {
    fun load(): PairedServer?

    /** Throws if the write did not reach storage. */
    fun save(server: PairedServer)

    fun clear()
}
