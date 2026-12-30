package mhc.privatecloud

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes

/**
 * For the open App: reports a new network, for example after the flight mode or when a VPN starts, and also when Android
 * has found the internet in it. A network without internet counts too, because the Core can be in the home network.
 * [onNoNetwork]: the last network is gone. Without one at the start Android reports nothing.
 */
class NetworkWatch(private val onReturn: () -> Unit, private val onNoNetwork: () -> Unit) : ConnectivityManager.NetworkCallback() {
    private var lastState: List<Any>? = null

    /** Android calls it directly after `onAvailable`, and for every change, for example of the signal strength. */
    override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
        val transports = PHYSICAL_TRANSPORTS.filter(networkCapabilities::hasTransport)
        val state = listOf(
            network,
            networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED),
            networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_SUSPENDED),
            // A VPN that is always on stays the same network. Only what it runs over comes back.
            transports,
        )
        if (state == lastState) return
        lastState = state
        val isVpnOverNothing = networkCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN) && transports.isEmpty()
        if (isVpnOverNothing) onNoNetwork() else onReturn()
    }

    override fun onLost(network: Network) {
        lastState = null
        onNoNetwork()
    }

    private companion object {
        val PHYSICAL_TRANSPORTS = listOf(
            NetworkCapabilities.TRANSPORT_WIFI,
            NetworkCapabilities.TRANSPORT_CELLULAR,
            NetworkCapabilities.TRANSPORT_ETHERNET,
            NetworkCapabilities.TRANSPORT_BLUETOOTH,
        )
    }
}

/**
 * For the closed App: Android starts it when there is a network, and it sends the changes that still wait.
 * shortcut: a restart of the device forgets it until the App opens; `setPersisted` with its permission if that matters.
 */
class WaitingChangesJob : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        val application = application as PrivateCloudApplication
        work = application.scope.launch(Dispatchers.Default) {
            val shouldTryAgain = application.sync.runForWaiting()
            jobFinished(params, false)
            if (shouldTryAgain) schedule(application, delay = RETRY_DELAY)
        }
        return true
    }

    /** The network is gone, for example. Android starts the job again when there is one. */
    override fun onStopJob(params: JobParameters): Boolean {
        work?.cancel()
        return true
    }

    companion object {
        private const val JOB_ID = 1

        /** Always the same: with the growing one of Android, the Core at home could wait for hours after the way back. */
        private val RETRY_DELAY = 15.minutes

        fun schedule(context: Context, delay: Duration = Duration.ZERO) {
            // Unlike NETWORK_TYPE_ANY, this also takes a home network without internet.
            val anyNetwork = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
                .build()
            val job = JobInfo.Builder(JOB_ID, ComponentName(context, WaitingChangesJob::class.java))
                .setRequiredNetwork(anyNetwork)
                .setMinimumLatency(delay.inWholeMilliseconds)
                .build()
            context.getSystemService(JobScheduler::class.java).schedule(job)
        }
    }
}
