package mhc.privatecloud

import android.content.Context
import mhc.privatecloud.logic.AddressStore
import mhc.privatecloud.logic.CoreAddress

/** Keeps the address of the Core on the device (SharedPreferences). */
class DeviceAddressStore(context: Context) : AddressStore {
    private val preferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    override fun read(): CoreAddress? = CoreAddress.parse(preferences.getString(CORE_ADDRESS_KEY, null))

    override fun write(address: CoreAddress) {
        preferences.edit().putString(CORE_ADDRESS_KEY, address.text).apply()
    }

    private companion object {
        const val CORE_ADDRESS_KEY = "core_address"
    }
}
