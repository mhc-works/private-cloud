package mhc.privatecloud

import android.app.Application
import androidx.room.Room
import androidx.sqlite.driver.AndroidSQLiteDriver
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.AlertSessionStore
import mhc.privatecloud.logic.BackupAlerts
import mhc.privatecloud.logic.Checklists
import mhc.privatecloud.logic.ItemDatabase
import mhc.privatecloud.logic.LocalItems
import mhc.privatecloud.logic.SessionStore
import mhc.privatecloud.logic.Sync

/** Holds what exists once per process: the local database and the Sync go on when Android creates the Activity again. */
class PrivateCloudApplication : Application() {
    /** For work that a rotation or leaving a page must not interrupt. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val addresses by lazy { DeviceAddressStore(this) }
    private val alertStore by lazy { DeviceAlertStore(this) }
    val sessions: SessionStore by lazy { AlertSessionStore(DeviceSessionStore(this), alertStore, notifications) }
    val notifications by lazy { BackupNotifications(this) }
    val alerts by lazy { BackupAlerts(sessions, alertStore, notifications) }
    val items by lazy {
        // Never with a destructive migration: the database holds changes that the Core does not have yet.
        LocalItems(
            Room.databaseBuilder(this, ItemDatabase::class.java, "items.db")
                .setDriver(AndroidSQLiteDriver())
                .setQueryCoroutineContext(Dispatchers.IO)
                .build(),
        )
    }
    val sync by lazy { Sync(items, addresses, sessions) }
    val checklists by lazy { Checklists(items, onChange = sync::request) }

    override fun onCreate() {
        super.onCreate()
        notifications.createChannel() // so that the settings of Android show it before the first message
        BackupCheckJob.schedule(this)
        scope.launch(Dispatchers.Default) { sync.runRequests() }
    }
}
