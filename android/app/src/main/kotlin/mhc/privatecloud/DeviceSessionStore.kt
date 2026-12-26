package mhc.privatecloud

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import mhc.privatecloud.logic.SessionStore
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the token of the Session on the device, encrypted (AES-GCM) with a key that never leaves the Android keystore;
 * the SharedPreferences hold only the ciphertext. If it cannot be read any more (key lost, data damaged), the device
 * counts as signed out. The token is never logged; backup is off.
 */
class DeviceSessionStore(context: Context) : SessionStore {
    private val preferences = context.getSharedPreferences("session", Context.MODE_PRIVATE)

    override fun read(): String? {
        val stored = preferences.getString(TOKEN_KEY, null) ?: return null
        return try {
            val encrypted = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, encryptionKey(), GCMParameterSpec(TAG_BITS, encrypted, 0, IV_LENGTH))
            String(cipher.doFinal(encrypted, IV_LENGTH, encrypted.size - IV_LENGTH), Charsets.UTF_8)
        } catch (e: GeneralSecurityException) {
            discard()
        } catch (e: IllegalArgumentException) { // no Base64, or too short
            discard()
        }
    }

    override fun write(token: String) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, encryptionKey()) // the keystore chooses a fresh IV
        val encrypted = cipher.iv + cipher.doFinal(token.toByteArray(Charsets.UTF_8))
        preferences.edit().putString(TOKEN_KEY, Base64.encodeToString(encrypted, Base64.NO_WRAP)).apply()
    }

    override fun clear() {
        preferences.edit().remove(TOKEN_KEY).apply()
    }

    private fun discard(): String? {
        clear()
        return null
    }

    private fun encryptionKey(): SecretKey {
        val keystore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keystore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(KEY_BITS)
                .build(),
        )
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val KEY_ALIAS = "mhc.privatecloud.session"
        const val KEY_BITS = 256
        const val CIPHER = "AES/GCM/NoPadding"
        const val TOKEN_KEY = "token"
        const val IV_LENGTH = 12
        const val TAG_BITS = 128
    }
}
