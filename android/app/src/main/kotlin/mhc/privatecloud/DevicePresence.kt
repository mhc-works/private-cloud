package mhc.privatecloud

import android.app.Activity
import android.app.KeyguardManager
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import kotlinx.coroutines.suspendCancellableCoroutine
import mhc.privatecloud.logic.Failure
import mhc.privatecloud.logic.PresenceAnswer
import mhc.privatecloud.logic.PresenceCheck
import kotlin.coroutines.resume

/** Asks for biometrics or the screen lock with the dialog of Android, which names [pageTitle]. */
class DevicePresence(private val activity: Activity, private val pageTitle: String) : PresenceCheck {
    override suspend fun ask(): PresenceAnswer {
        // Biometrics need a screen lock too. The codes of the dialog do not name this case on every device.
        if (!activity.getSystemService(KeyguardManager::class.java).isDeviceSecure) {
            return PresenceAnswer.Failed(Failure.ScreenLockMissing)
        }
        return suspendCancellableCoroutine { continuation ->
            val cancellation = CancellationSignal()
            continuation.invokeOnCancellation { cancellation.cancel() }
            val callback = object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                    continuation.resume(PresenceAnswer.Confirmed)

                override fun onAuthenticationError(errorCode: Int, errorText: CharSequence) = continuation.resume(
                    when (errorCode) {
                        // The second one: Android closed the dialog, for example because the User left the App.
                        BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, BiometricPrompt.BIOMETRIC_ERROR_CANCELED ->
                            PresenceAnswer.Cancelled
                        else -> PresenceAnswer.Failed(Failure.PresenceNotChecked)
                    },
                )
            }
            BiometricPrompt.Builder(activity)
                .setTitle(pageTitle)
                .setSubtitle(activity.getString(R.string.page_lock_prompt))
                .setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL)
                .build()
                .authenticate(cancellation, activity.mainExecutor, callback)
        }
    }
}
