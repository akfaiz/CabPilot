package com.akfaiz.cabpilot.data

import android.annotation.SuppressLint
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.akfaiz.cabpilot.core.domain.CredentialRepository
import com.akfaiz.cabpilot.core.domain.PairedServer
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.serialization.json.Json

/**
 * Keeps the [PairedServer] encrypted with an AES-256-GCM key that lives in the Android Keystore
 * and cannot be exported. The ciphertext is excluded from backup. If the key is gone or the data
 * is damaged, the device is simply unpaired: it never falls back to plain text.
 */
class CredentialStore(context: Context) : CredentialRepository {
    private val preferences = context.applicationContext.getSharedPreferences("paired_server", Context.MODE_PRIVATE)
    private val json = Json { ignoreUnknownKeys = true }

    override fun load(): PairedServer? {
        val stored = preferences.getString(KEY, null) ?: return null
        return try {
            val bytes = Base64.decode(stored, Base64.NO_WRAP)
            val iv = bytes.copyOfRange(0, IV_BYTES)
            val cipher = Cipher.getInstance(TRANSFORMATION).apply {
                init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, iv))
            }
            json.decodeFromString(PairedServer.serializer(), cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES).decodeToString())
        } catch (_: Exception) {
            clear()
            null
        }
    }

    // commit(), not apply(): losing the credential silently after "paired" would be worse than a
    // few milliseconds of blocking, and only commit() reports whether the write reached storage.
    @SuppressLint("ApplySharedPref", "UseKtx")
    override fun save(server: PairedServer) {
        val cipher = Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val encrypted = cipher.doFinal(json.encodeToString(PairedServer.serializer(), server).encodeToByteArray())
        val stored = Base64.encodeToString(cipher.iv + encrypted, Base64.NO_WRAP)
        check(preferences.edit().putString(KEY, stored).commit()) { "could not store the pairing" }
    }

    @SuppressLint("ApplySharedPref", "UseKtx")
    override fun clear() {
        preferences.edit().remove(KEY).commit()
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "cabpilot.pairing.v1"
        const val KEY = "server"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
