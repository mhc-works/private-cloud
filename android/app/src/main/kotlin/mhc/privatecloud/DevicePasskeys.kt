package mhc.privatecloud

import android.app.Activity
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.CreateCredentialCancellationException
import androidx.credentials.exceptions.CreateCredentialException
import androidx.credentials.exceptions.CreateCredentialInterruptedException
import androidx.credentials.exceptions.CreateCredentialNoCreateOptionException
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialException
import androidx.credentials.exceptions.GetCredentialInterruptedException
import androidx.credentials.exceptions.NoCredentialException
import androidx.credentials.exceptions.publickeycredential.CreatePublicKeyCredentialDomException
import androidx.credentials.exceptions.publickeycredential.GetPublicKeyCredentialDomException
import mhc.privatecloud.logic.PasskeyAnswer
import mhc.privatecloud.logic.PasskeyProblem
import mhc.privatecloud.logic.Passkeys

/**
 * Creates and offers passkeys through the Credential Manager of Android, part of the system since Android 14. Options and
 * answers pass unchanged. The password manager that the User chose on the device decides where a passkey is stored.
 * Android gives passkeys only if the domain in the options names this App in `/.well-known/assetlinks.json`.
 */
class DevicePasskeys(private val activity: Activity) : Passkeys {
    private val credentialManager = CredentialManager.create(activity)

    override suspend fun create(optionsJson: String): PasskeyAnswer = try {
        val response = credentialManager.createCredential(activity, CreatePublicKeyCredentialRequest(optionsJson))
        if (response is CreatePublicKeyCredentialResponse) {
            PasskeyAnswer.Given(response.registrationResponseJson)
        } else {
            PasskeyAnswer.Failed(PasskeyProblem.OTHER)
        }
    } catch (e: CreateCredentialCancellationException) {
        PasskeyAnswer.Cancelled
    } catch (e: CreateCredentialInterruptedException) {
        PasskeyAnswer.Failed(PasskeyProblem.INTERRUPTED)
    } catch (e: CreateCredentialNoCreateOptionException) {
        PasskeyAnswer.Failed(PasskeyProblem.NO_PROVIDER)
    } catch (e: CreatePublicKeyCredentialDomException) {
        PasskeyAnswer.Failed(PasskeyProblem.APP_NOT_LINKED)
    } catch (e: CreateCredentialException) {
        PasskeyAnswer.Failed(PasskeyProblem.OTHER)
    }

    override suspend fun signIn(optionsJson: String): PasskeyAnswer = try {
        val request = GetCredentialRequest(listOf(GetPublicKeyCredentialOption(optionsJson)))
        val credential = credentialManager.getCredential(activity, request).credential
        if (credential is PublicKeyCredential) {
            PasskeyAnswer.Given(credential.authenticationResponseJson)
        } else {
            PasskeyAnswer.Failed(PasskeyProblem.OTHER)
        }
    } catch (e: GetCredentialCancellationException) {
        PasskeyAnswer.Cancelled
    } catch (e: GetCredentialInterruptedException) {
        PasskeyAnswer.Failed(PasskeyProblem.INTERRUPTED)
    } catch (e: NoCredentialException) {
        PasskeyAnswer.Failed(PasskeyProblem.NO_PASSKEY)
    } catch (e: GetPublicKeyCredentialDomException) {
        PasskeyAnswer.Failed(PasskeyProblem.APP_NOT_LINKED)
    } catch (e: GetCredentialException) {
        PasskeyAnswer.Failed(PasskeyProblem.OTHER)
    }
}
