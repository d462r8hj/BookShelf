package de.raphaelhenkel.bookshelf.core

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey

/** Passwords and API keys, encrypted with a key from the Android keystore. */
class Secrets(context: Context) {
    private val prefs: SharedPreferences = EncryptedSharedPreferences.create(
        context,
        "secrets",
        MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
    )

    fun secret(serverId: String): String? = prefs.getString("secret-$serverId", null)
    fun kosync(serverId: String): String? = prefs.getString("kosync-$serverId", null)

    fun save(serverId: String, secret: String, kosync: String?) {
        prefs.edit()
            .putString("secret-$serverId", secret)
            .apply { if (kosync.isNullOrEmpty()) remove("kosync-$serverId") else putString("kosync-$serverId", kosync) }
            .apply()
    }

    fun remove(serverId: String) {
        prefs.edit().remove("secret-$serverId").remove("kosync-$serverId").apply()
    }
}
