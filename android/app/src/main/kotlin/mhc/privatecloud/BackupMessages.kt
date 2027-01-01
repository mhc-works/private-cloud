package mhc.privatecloud

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.AlertKind
import mhc.privatecloud.logic.AlertNotifier
import mhc.privatecloud.logic.BackupAlert
import mhc.privatecloud.logic.BackupTarget
import mhc.privatecloud.logic.CoreConnection
import java.util.concurrent.ConcurrentHashMap
import kotlin.time.Duration.Companion.hours

/** The messages about the Backup that the device shows itself. They name no address and no disk. */
class BackupNotifications(private val context: Context) : AlertNotifier {
    private val manager = context.getSystemService(NotificationManager::class.java)

    fun createChannel() {
        val name = context.getString(R.string.backup_title)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_DEFAULT))
    }

    /** Neither the App nor the channel is switched off. */
    val areAllowed: Boolean
        get() = manager.areNotificationsEnabled() &&
            manager.getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE

    override fun show(alert: BackupAlert): Boolean {
        if (!areAllowed) return false
        val title = when (alert.kind) {
            AlertKind.BACKUP_TOO_OLD -> R.string.alert_too_old
            AlertKind.BACKUP_FAILED -> R.string.alert_backup_failed
            AlertKind.TRIAL_FAILED -> R.string.alert_trial_failed
        }
        val text = when (alert.target) {
            null -> context.getString(R.string.alert_too_old_text)
            BackupTarget.DISK -> context.getString(R.string.alert_target_text, context.getString(R.string.backup_disk))
            BackupTarget.PROVIDER -> context.getString(R.string.alert_target_text, context.getString(R.string.backup_provider))
        }
        val openBackup = Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .putExtra(EXTRA_OPEN_BACKUP, true)
        val notification = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_sync_problem)
            .setContentTitle(context.getString(title))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(
                PendingIntent.getActivity(context, 0, openBackup, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT),
            )
            .setAutoCancel(true)
            .build()
        manager.notify(alert.toString(), NOTIFICATION_ID, notification)
        return true
    }

    override fun withdrawAll() = manager.cancelAll()

    companion object {
        const val EXTRA_OPEN_BACKUP = "mhc.privatecloud.OPEN_BACKUP"
        private const val CHANNEL = "backup"

        /** The tag tells the messages apart. */
        private const val NOTIFICATION_ID = 1
    }
}

/**
 * Looks at the Backup from time to time, also with the App closed, after a restart of the device and without a network:
 * a Pi or a network that is off must not look like success. A second job waits for a network: Android can block the network
 * of an App that is rarely open, except for such a job, and then the last known state would get old without a reason.
 */
class BackupCheckJob : JobService() {
    private val works = ConcurrentHashMap<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        val application = application as PrivateCloudApplication
        works[params.jobId] = application.scope.launch(Dispatchers.Default) {
            application.addresses.read()?.let { application.alerts.check(CoreConnection(it)) }
            jobFinished(params, false)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        works.remove(params.jobId)?.cancel()
        return false // the next period comes anyway
    }

    companion object {
        /** Others than that of [WaitingChangesJob]. */
        private const val JOB_ID = 2
        private const val JOB_ID_WITH_NETWORK = 3
        private val CHECK_PERIOD = 6.hours

        /** A job that is planned already keeps its period: to plan it again would start the period anew. */
        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            for (jobId in listOf(JOB_ID, JOB_ID_WITH_NETWORK)) {
                if (scheduler.getPendingJob(jobId) != null) continue
                val job = JobInfo.Builder(jobId, ComponentName(context, BackupCheckJob::class.java))
                    .setPeriodic(CHECK_PERIOD.inWholeMilliseconds)
                    .setPersisted(true)
                if (jobId == JOB_ID_WITH_NETWORK) job.setRequiredNetwork(anyNetwork())
                scheduler.schedule(job.build())
            }
        }
    }
}
