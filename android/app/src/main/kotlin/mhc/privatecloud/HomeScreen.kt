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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.CoreState
import mhc.privatecloud.logic.Failure
import mhc.privatecloud.logic.HomeFlow
import mhc.privatecloud.logic.HomeSection
import mhc.privatecloud.logic.HomeView
import mhc.privatecloud.logic.SetupForm
import mhc.privatecloud.logic.SignInForm

/**
 * The App without a Session: the state of the Core, the Setup or the sign-in, and the address of the Core. The flow is in
 * [HomeFlow].
 */
@Composable
fun HomeScreen(viewState: MutableState<HomeView>, app: AppActions, waitingCount: Int) {
    var view by viewState
    val flow = app.flow
    val scope = rememberCoroutineScope()

    LoadCoreState(viewState, flow)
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
                    HomeSection.SETUP -> SetupSection(
                        form = view.setup,
                        onNameChange = { view = flow.setupNameChanged(view, it) },
                        onCodeChange = { view = flow.setupCodeChanged(view, it) },
                        onStart = {
                            val form = view.setup
                            view = flow.setupStarted(view)
                            scope.launch {
                                val result = app.passkeyAccess(address).setUp(form.name, form.code)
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
                                    val result = app.passkeyAccess(address).signIn()
                                    view = flow.signInFinished(view, result)
                                }
                            },
                            onOpenRecovery = { view = flow.recoveryOpened(view) },
                            onCodeChange = { view = flow.recoveryCodeChanged(view, it) },
                            onRecover = {
                                val code = view.signIn.code
                                view = flow.recoveryStarted(view)
                                scope.launch {
                                    val result = app.passkeyAccess(address).recover(code)
                                    view = flow.recoveryFinished(view, result)
                                }
                            },
                        )
                    }
                    HomeSection.ACCOUNT, HomeSection.NONE -> Unit
                }
            }

            AddressSection(
                view = view,
                hasDefault = flow.defaultAddress != null,
                onChange = { view = flow.addressChanged(view, it) },
                onSave = { view = flow.saveAddress(view, waitingCount) },
                onUseDefault = { view = flow.useDefaultAddress(view, waitingCount) },
            )
            view.addressWarning?.let { count ->
                ConfirmationDialog(
                    text = pluralStringResource(R.plurals.address_warning, count, count),
                    confirmation = stringResource(R.string.delete_and_continue),
                    onConfirm = { view = flow.saveAddress(view, waitingCount) },
                    onDismiss = { view = flow.addressChanged(view, view.address?.text.orEmpty()) },
                )
            }
        }
    }
}

/** Asks the Core for its state, at first and after each `refresh`. */
@Composable
fun LoadCoreState(viewState: MutableState<HomeView>, flow: HomeFlow) {
    var view by viewState
    LaunchedEffect(view.address, view.refreshCount) {
        view = flow.loading(view)
        val state = flow.load(view.address)
        view = flow.loaded(view, state)
    }
}

@Composable
fun FailureText(failure: Failure, color: Color = MaterialTheme.colorScheme.error) {
    Text(
        failureText(failure),
        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        style = MaterialTheme.typography.bodyLarge,
        color = color,
    )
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

/** [isQuiet]: small, and without an explanation if everything works. */
@Composable
fun CoreStateText(state: CoreState, isQuiet: Boolean = false) {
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
        Text(
            stringResource(title),
            style = if (isQuiet) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.titleLarge,
            color = color,
        )
        if (text != null && !(isQuiet && state is CoreState.Ok)) {
            Text(text, style = if (isQuiet) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.bodyLarge)
        }
    }
}
