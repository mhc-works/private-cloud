package mhc.privatecloud

import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import mhc.privatecloud.logic.Account
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.CoreConnection
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.PasskeyAccess

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val sessions = DeviceSessionStore(applicationContext)
        val flow = HomeFlow(DeviceAddressStore(applicationContext), sessions, CoreAddress.parse(BuildConfig.CORE_DEFAULT_ADDRESS))
        // The dialog for the passkey needs the Activity, not the context of the application.
        val passkeys = DevicePasskeys(this)
        // The name in the device list: from the settings of the device, otherwise its model.
        val deviceName = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        val actions = HomeActions(
            passkeyAccess = { address -> PasskeyAccess(CoreConnection(address), passkeys, sessions, deviceName) },
            account = { address -> Account(CoreConnection(address), sessions) },
        )
        setContent {
            PrivateCloudTheme {
                HomeScreen(flow, actions)
            }
        }
    }
}
