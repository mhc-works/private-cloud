package mhc.privatecloud

import android.content.Context
import mhc.privatecloud.logic.AlertStore

/** What the messages about the Backup remember. No secret; backup of the App data is off. */
class DeviceAlertStore(context: Context) : AlertStore {
    private val preferences = context.getSharedPreferences("backup_alerts", Context.MODE_PRIVATE)

    override fun read(): String? = preferences.getString(KEY, null)

    override fun write(text: String?) {
        preferences.edit().putString(KEY, text).apply()
    }

    private companion object {
        const val KEY = "memory"
    }
}
