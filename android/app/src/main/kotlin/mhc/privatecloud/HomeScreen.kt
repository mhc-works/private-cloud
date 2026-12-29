package mhc.privatecloud

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.Account
import mhc.privatecloud.logic.AccountView
import mhc.privatecloud.logic.CoreAddress
import mhc.privatecloud.logic.CoreState
import mhc.privatecloud.logic.Device
import mhc.privatecloud.logic.Failure
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.HomeSection
import mhc.privatecloud.logic.HomeView
import mhc.privatecloud.logic.PasskeyAccess
import mhc.privatecloud.logic.SetupForm
import mhc.privatecloud.logic.SignInForm
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** What the home screen starts in a Core; the Activity connects it with the passkeys and the stored Session. */
class HomeActions(
    val passkeyAccess: (CoreAddress) -> PasskeyAccess,
    val account: (CoreAddress) -> Account,
)

/**
 * The home screen shows the state of the Core. Without a Session it offers the Setup or the sign-in and lets the User
 * change the address of the Core; with a Session it shows the devices. The flow is in [HomeFlow].
 */
@Composable
fun HomeScreen(flow: HomeFlow, actions: HomeActions) {
    // After a rotation the typed address and the name stay; Setup Code and Recovery Code are not kept.
    var view by rememberSaveable(
        saver = listSaver<MutableState<HomeView>, String>(
            save = { listOf(it.value.addressInput, it.value.setup.name) },
            restore = { (addressInput, name) ->
                mutableStateOf(flow.setupNameChanged(flow.addressChanged(flow.start(), addressInput), name))
            },
        ),
    ) { mutableStateOf(flow.start()) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(view.address, view.refreshCount) {
        view = flow.loading(view)
        val state = flow.load(view.address)
        view = flow.loaded(view, state)
    }
    // Loading the overview also checks whether the Session is still valid.
    LaunchedEffect(view.address, view.refreshCount, view.isSignedIn) {
        val address = view.address
        if (view.isSignedIn && address != null) {
            val overview = actions.account(address).overview()
            view = flow.overviewLoaded(view, overview)
        }
    }

    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(
            modifier = Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium)
            CoreStateText(view.state)
            val address = view.address
            if (address != null) {
                OutlinedButton(onClick = { view = flow.refresh(view) }) {
                    Text(stringResource(R.string.refresh))
                }

                when (view.section) {
                    HomeSection.ACCOUNT -> AccountSection(
                        account = view.account,
                        onSignOutDevice = { id ->
                            scope.launch {
                                val result = actions.account(address).signOutDevice(id)
                                view = flow.deviceSignedOut(view, result)
                            }
                        },
                        onSignOut = {
                            scope.launch {
                                val result = actions.account(address).signOut()
                                view = flow.signedOut(view, result)
                            }
                        },
                    )
                    HomeSection.SETUP -> SetupSection(
                        form = view.setup,
                        onNameChange = { view = flow.setupNameChanged(view, it) },
                        onCodeChange = { view = flow.setupCodeChanged(view, it) },
                        onStart = {
                            val form = view.setup
                            view = flow.setupStarted(view)
                            scope.launch {
                                val result = actions.passkeyAccess(address).setUp(form.name, form.code)
                                view = flow.setupFinished(view, result)
                            }
                        },
                    )
                    HomeSection.SIGN_IN -> {
                        // If the Setup failed on this device although the Core completed it (answer lost, Session not
                        // stored), its failure stays visible.
                        view.setup.failure?.let { FailureText(it) }
                        SignInSection(
                            form = view.signIn,
                            onSignIn = {
                                view = flow.signInStarted(view)
                                scope.launch {
                                    val result = actions.passkeyAccess(address).signIn()
                                    view = flow.signInFinished(view, result)
                                }
                            },
                            onOpenRecovery = { view = flow.recoveryOpened(view) },
                            onCodeChange = { view = flow.recoveryCodeChanged(view, it) },
                            onRecover = {
                                val code = view.signIn.code
                                view = flow.recoveryStarted(view)
                                scope.launch {
                                    val result = actions.passkeyAccess(address).recover(code)
                                    view = flow.recoveryFinished(view, result)
                                }
                            },
                        )
                    }
                    HomeSection.NONE -> Unit
                }
            }

            if (view.section != HomeSection.ACCOUNT) {
                AddressSection(
                    view = view,
                    hasDefault = flow.defaultAddress != null,
                    onChange = { view = flow.addressChanged(view, it) },
                    onSave = { view = flow.saveAddress(view) },
                    onUseDefault = { view = flow.useDefaultAddress(view) },
                )
            }
        }
    }
}

@Composable
private fun FailureText(failure: Failure) {
    Text(failureText(failure), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.error)
}

@Composable
private fun AddressSection(
    view: HomeView,
    hasDefault: Boolean,
    onChange: (String) -> Unit,
    onSave: () -> Unit,
    onUseDefault: () -> Unit,
) {
    Text(stringResource(R.string.address_title), style = MaterialTheme.typography.titleMedium)
    OutlinedTextField(
        value = view.addressInput,
        onValueChange = onChange,
        modifier = Modifier.fillMaxWidth(),
        singleLine = true,
        isError = view.addressProblem != null,
        supportingText = { view.addressProblem?.let { Text(stringResource(addressProblemText(it))) } },
        label = { Text(stringResource(R.string.address_label)) },
    )
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Button(onClick = onSave, enabled = view.canChangeAddress) {
            Text(stringResource(R.string.address_save))
        }
        if (hasDefault) {
            OutlinedButton(onClick = onUseDefault, enabled = view.canChangeAddress) {
                Text(stringResource(R.string.address_default))
            }
        }
    }
}

/** Sign-in with an existing passkey, or with a Recovery Code if the passkey is lost. */
@Composable
private fun SignInSection(
    form: SignInForm,
    onSignIn: () -> Unit,
    onOpenRecovery: () -> Unit,
    onCodeChange: (String) -> Unit,
    onRecover: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(stringResource(R.string.sign_in_title), style = MaterialTheme.typography.titleLarge)
        Text(stringResource(R.string.sign_in_text), style = MaterialTheme.typography.bodyLarge)
        form.failure?.let { FailureText(it) }
        Button(onClick = onSignIn, enabled = !form.isRunning) {
            Text(stringResource(if (form.isRunning && !form.isRecovering) R.string.sign_in_running else R.string.sign_in_start))
        }
        if (!form.isRecovering) {
            TextButton(onClick = onOpenRecovery, enabled = !form.isRunning) {
                Text(stringResource(R.string.recovery_open))
            }
        } else {
            Text(stringResource(R.string.recovery_title), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(R.string.recovery_text), style = MaterialTheme.typography.bodyLarge)
            CodeField(
                code = form.code,
                onCodeChange = onCodeChange,
                enabled = !form.isRunning,
                label = stringResource(R.string.recovery_code),
                help = stringResource(R.string.recovery_code_help, stringResource(R.string.recovery_code_command)),
            )
            OutlinedButton(onClick = onRecover, enabled = !form.isRunning) {
                Text(stringResource(if (form.isRunning) R.string.recovery_running else R.string.recovery_start))
            }
        }
    }
}

/** The field for a code from the Pi. */
@Composable
private fun CodeField(code: String, onCodeChange: (String) -> Unit, enabled: Boolean, label: String, help: String) {
    OutlinedTextField(
        value = code,
        onValueChange = onCodeChange,
        modifier = Modifier.fillMaxWidth(),
        singleLine = true,
        enabled = enabled,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false),
        supportingText = { Text(help) },
        label = { Text(label) },
    )
}

/** Who is signed in, the devices with their last use, and the sign-out. */
@Composable
private fun AccountSection(account: AccountView, onSignOutDevice: (String) -> Unit, onSignOut: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        val overview = account.overview
        if (overview == null) {
            Text(stringResource(R.string.account_loading), style = MaterialTheme.typography.bodyLarge)
        } else {
            Text(stringResource(R.string.account_signed_in_as, overview.userName), style = MaterialTheme.typography.titleLarge)
            Text(stringResource(R.string.devices_title), style = MaterialTheme.typography.titleMedium)
            overview.devices.forEach { DeviceRow(it, onSignOutDevice) }
        }
        account.failure?.let { FailureText(it) }
        OutlinedButton(onClick = onSignOut) { Text(stringResource(R.string.sign_out)) }
    }
}

@Composable
private fun DeviceRow(device: Device, onSignOut: (String) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(modifier = Modifier.weight(1f)) {
            val name = device.name ?: stringResource(R.string.device_without_name)
            Text(if (device.isCurrent) stringResource(R.string.device_current, name) else name, style = MaterialTheme.typography.bodyLarge)
            val format = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT).localizedBy(textLocale())
            val lastUsed = device.lastUsedAt.atZoneSameInstant(ZoneId.systemDefault()).format(format)
            Text(stringResource(R.string.device_last_used, lastUsed), style = MaterialTheme.typography.bodyMedium)
        }
        // The button below the list signs out this device.
        if (!device.isCurrent) {
            OutlinedButton(onClick = { onSignOut(device.id) }) { Text(stringResource(R.string.device_sign_out)) }
        }
    }
}

/** Name, Setup Code from the Pi, then the passkey of the device. */
@Composable
private fun SetupSection(form: SetupForm, onNameChange: (String) -> Unit, onCodeChange: (String) -> Unit, onStart: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(stringResource(R.string.setup_title), style = MaterialTheme.typography.titleLarge)
        Text(stringResource(R.string.setup_text), style = MaterialTheme.typography.bodyLarge)
        OutlinedTextField(
            value = form.name,
            onValueChange = onNameChange,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            enabled = !form.isRunning,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            supportingText = { Text(stringResource(R.string.setup_username_help)) },
            label = { Text(stringResource(R.string.setup_username)) },
        )
        CodeField(
            code = form.code,
            onCodeChange = onCodeChange,
            enabled = !form.isRunning,
            label = stringResource(R.string.setup_code),
            help = stringResource(R.string.setup_code_help, stringResource(R.string.setup_code_command)),
        )
        form.failure?.let { FailureText(it) }
        Button(onClick = onStart, enabled = !form.isRunning) {
            Text(stringResource(if (form.isRunning) R.string.setup_running else R.string.setup_start))
        }
    }
}

@Composable
private fun CoreStateText(state: CoreState) {
    val errorColor = MaterialTheme.colorScheme.error
    val neutralColor = MaterialTheme.colorScheme.onBackground
    val (title, text, color) = when (state) {
        CoreState.NoAddress -> Triple(R.string.state_no_address_title, stringResource(R.string.state_no_address_text), neutralColor)
        CoreState.Loading -> Triple(R.string.state_loading_title, null, neutralColor)
        is CoreState.Ok -> Triple(R.string.state_ok_title, stringResource(R.string.state_ok_text), PrivateCloudColors.ok)
        is CoreState.Degraded -> Triple(
            R.string.state_degraded_title,
            stringResource(if (state.isDatabaseReachable) R.string.state_degraded_other else R.string.state_degraded_database_unreachable),
            errorColor,
        )
        is CoreState.Unreachable -> Triple(R.string.state_unreachable_title, failureText(state.failure), errorColor)
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(stringResource(title), style = MaterialTheme.typography.titleLarge, color = color)
        if (text != null) Text(text, style = MaterialTheme.typography.bodyLarge)
    }
}
