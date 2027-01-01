package mhc.privatecloud

import android.content.Intent
import android.net.ConnectivityManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.Account
import mhc.privatecloud.logic.BackupControl
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.CoreConnection
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.PasskeyAccess
import kotlin.time.Duration.Companion.minutes

class MainActivity : ComponentActivity() {
    private val connectivity by lazy { getSystemService(ConnectivityManager::class.java) }
    private val sync get() = (application as PrivateCloudApplication).sync
    private val networkWatch = NetworkWatch(
        onReturn = {
            sync.networkChanged(isAvailable = true)
            sync.request()
        },
        onNoNetwork = { sync.networkChanged(isAvailable = false) },
    )

    /** A tap on a message about the Backup; it waits for the sign-in if there is no Session. */
    private val isBackupRequested = MutableStateFlow(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Not after Android created the Activity again: the User can be elsewhere by now.
        if (savedInstanceState == null) handle(intent)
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
            sync = sync,
            checklists = application.checklists,
            scope = application.scope,
            passkeyAccess = { address -> PasskeyAccess(CoreConnection(address), passkeys, sessions, deviceName) },
            account = { address -> Account(CoreConnection(address), sessions, items) },
            backup = { address -> BackupControl(CoreConnection(address), sessions, application.alerts::remember) },
            isBackupRequested = isBackupRequested,
        )
        lifecycleScope.launch {
            // Also the Core can be back while the network stays the same, for example after a restart.
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                sync.status.collectLatest {
                    while (it.result?.isWorthRepeating == true) {
                        delay(RETRY_DELAY)
                        sync.request()
                    }
                }
            }
        }
        setContent {
            PrivateCloudTheme {
                App(actions)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent) {
        if (intent.getBooleanExtra(BackupNotifications.EXTRA_OPEN_BACKUP, false)) isBackupRequested.value = true
    }

    /** Every time the User opens the App. */
    override fun onStart() {
        super.onStart()
        sync.networkChanged(isAvailable = connectivity.activeNetwork != null)
        sync.request()
        connectivity.registerDefaultNetworkCallback(networkWatch)
    }

    override fun onStop() {
        connectivity.unregisterNetworkCallback(networkWatch)
        WaitingChangesJob.schedule(this)
        super.onStop()
    }

    private companion object {
        /** Shorter than for the closed App, because the User is waiting. */
        val RETRY_DELAY = 1.minutes
    }
}
