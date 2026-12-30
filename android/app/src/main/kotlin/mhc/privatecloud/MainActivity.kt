package mhc.privatecloud

import android.net.ConnectivityManager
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
    private val connectivity by lazy { getSystemService(ConnectivityManager::class.java) }
    private val networkReturn = NetworkReturn { (application as PrivateCloudApplication).sync.request() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val application = application as PrivateCloudApplication
        val sessions = application.sessions
        val items = application.items
        // The dialog for the passkey needs the Activity, not the context of the application.
        val passkeys = DevicePasskeys(this)
        // The name in the device list: from the settings of the device, otherwise its model.
        val deviceName = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        val actions = AppActions(
            flow = HomeFlow(application.addresses, sessions, CoreAddress.parse(BuildConfig.CORE_DEFAULT_ADDRESS)),
            sessions = sessions,
            items = items,
            sync = application.sync,
            checklists = application.checklists,
            scope = application.scope,
            passkeyAccess = { address -> PasskeyAccess(CoreConnection(address), passkeys, sessions, deviceName) },
            account = { address -> Account(CoreConnection(address), sessions, items) },
        )
        setContent {
            PrivateCloudTheme {
                App(actions)
            }
        }
    }

    /** Every time the User opens the App. */
    override fun onStart() {
        super.onStart()
        (application as PrivateCloudApplication).sync.request()
        connectivity.registerDefaultNetworkCallback(networkReturn)
    }

    override fun onStop() {
        connectivity.unregisterNetworkCallback(networkReturn)
        WaitingChangesJob.schedule(this)
        super.onStop()
    }
}
