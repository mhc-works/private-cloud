package mhc.privatecloud.logic

/** Port to the stored address of the Core. */
interface AddressStore {
    /** `null` if there is no valid stored address. */
    fun read(): CoreAddress?
    fun write(address: CoreAddress)
}

/** What the home screen offers below the state of the Core. */
enum class HomeSection {
    /** This device has a Session. */
    ACCOUNT,

    /** The Core has no User yet. */
    SETUP,

    /** The Core has a User, but this device has no Session. */
    SIGN_IN,

    /** The Core does not answer or not everything works. */
    NONE,
}

data class SetupForm(
    val name: String = "",
    val code: String = "",
    val failure: Failure? = null,
    val isRunning: Boolean = false,
)

/** `failure` also says why a Session ended. `isRecovering`: the field for the Recovery Code is open. */
data class SignInForm(
    val failure: Failure? = null,
    val isRunning: Boolean = false,
    val code: String = "",
    val isRecovering: Boolean = false,
)

/** `overview` is `null` until it is loaded. */
data class AccountView(val overview: Overview? = null, val failure: Failure? = null)

/** Everything the home screen shows. A higher `refreshCount` makes it load the state again. */
data class HomeView(
    val address: CoreAddress?,
    val state: CoreState,
    val addressInput: String,
    val addressProblem: AddressProblem? = null,
    val refreshCount: Int = 0,
    val isSignedIn: Boolean = false,
    val setup: SetupForm = SetupForm(),
    val signIn: SignInForm = SignInForm(),
    val account: AccountView = AccountView(),
    /** How many Items another address would delete although the Core may lack them; `null` without such a warning. */
    val addressWarning: Int? = null,
) {
    val section: HomeSection
        get() = when {
            isSignedIn -> HomeSection.ACCOUNT
            state is CoreState.Ok -> if (state.isSetupOpen) HomeSection.SETUP else HomeSection.SIGN_IN
            else -> HomeSection.NONE
        }

    /** While a passkey is in use the address must stay: the Session that arrives belongs to it. */
    val canChangeAddress: Boolean get() = !setup.isRunning && !signIn.isRunning
}

/**
 * The flow of the home screen without a user interface. Each step takes the current [HomeView] and returns the next one.
 *
 * The token belongs to the stored address and never goes to another host: the address is stored before a Session can
 * arrive, and another address forgets the Session.
 */
class HomeFlow(
    private val addresses: AddressStore,
    private val sessions: SessionStore,
    /** From the build configuration; `null` if the build has none. */
    val defaultAddress: CoreAddress?,
    private val queryState: suspend (CoreAddress) -> CoreState = { coreState(CoreConnection(it)) },
) {
    fun start(): HomeView {
        val storedAddress = addresses.read()
        if (storedAddress == null) sessions.clear()
        val address = storedAddress ?: defaultAddress
        return HomeView(
            address = address,
            state = if (address == null) CoreState.NoAddress else CoreState.Loading,
            addressInput = address?.text.orEmpty(),
            isSignedIn = isSignedIn(),
        )
    }

    // --- State of the Core ---

    fun refresh(view: HomeView) = view.copy(refreshCount = view.refreshCount + 1)

    fun loading(view: HomeView) = view.copy(state = CoreState.Loading)

    suspend fun load(address: CoreAddress?): CoreState = if (address == null) CoreState.NoAddress else queryState(address)

    fun loaded(view: HomeView, state: CoreState) = view.copy(state = state)

    // --- Address ---

    fun addressChanged(view: HomeView, text: String) = view.copy(addressInput = text, addressProblem = null, addressWarning = null)

    /**
     * Takes over the input if it is a valid address; otherwise only the problem appears. Another address deletes the Items
     * on this device ([LocalItems.deleteUnlessFrom]). If there are [itemCount] of them, their Session has ended and the Core may lack them: the first call only
     * warns; the second one follows after the User agreed.
     */
    fun saveAddress(view: HomeView, itemCount: Int): HomeView = when (val check = CoreAddress.check(view.addressInput)) {
        is AddressCheck.Valid -> useAddress(view, check.address, itemCount)
        is AddressCheck.Invalid -> view.copy(addressProblem = check.problem)
    }

    fun useDefaultAddress(view: HomeView, itemCount: Int): HomeView =
        if (defaultAddress == null) view else useAddress(view, defaultAddress, itemCount)

    private fun useAddress(view: HomeView, address: CoreAddress, itemCount: Int): HomeView {
        if (!view.canChangeAddress) return view
        val isOtherCore = address != view.address
        if (isOtherCore && itemCount > 0 && view.addressWarning == null) {
            return view.copy(addressInput = address.text, addressProblem = null, addressWarning = itemCount)
        }
        if (isOtherCore) sessions.clear()
        addresses.write(address)
        val changed = refresh(view.copy(address = address, addressInput = address.text, addressProblem = null, addressWarning = null))
        return if (isOtherCore) withoutSession(changed, reason = null) else changed
    }

    // --- Setup ---

    fun setupNameChanged(view: HomeView, name: String) = view.copy(setup = view.setup.copy(name = name, failure = null))

    fun setupCodeChanged(view: HomeView, code: String) = view.copy(setup = view.setup.copy(code = code, failure = null))

    fun setupStarted(view: HomeView): HomeView {
        storeAddress(view)
        return view.copy(setup = view.setup.copy(isRunning = true, failure = null))
    }

    /**
     * After a success the state is loaded again: it still says that the Setup is open, and a sign-out would lead there.
     * A failure stays visible even if the Core then reports a completed Setup and the form disappears.
     */
    fun setupFinished(view: HomeView, result: SignInResult): HomeView {
        val form = view.setup.copy(isRunning = false)
        return when (result) {
            SignInResult.SignedIn -> refresh(view.copy(isSignedIn = isSignedIn(), setup = form.copy(code = "")))
            SignInResult.Cancelled -> view.copy(setup = form)
            is SignInResult.Failed -> refresh(view.copy(setup = form.copy(failure = result.failure)))
        }
    }

    // --- Sign-in and recovery ---

    fun signInStarted(view: HomeView): HomeView {
        storeAddress(view)
        return view.copy(signIn = SignInForm(isRunning = true))
    }

    fun signInFinished(view: HomeView, result: SignInResult): HomeView = when (result) {
        SignInResult.SignedIn -> view.copy(isSignedIn = isSignedIn(), signIn = SignInForm(), account = AccountView(), setup = SetupForm())
        SignInResult.Cancelled -> view.copy(signIn = SignInForm())
        is SignInResult.Failed -> view.copy(signIn = SignInForm(failure = result.failure))
    }

    fun recoveryOpened(view: HomeView) = view.copy(signIn = view.signIn.copy(isRecovering = true, failure = null))

    fun recoveryCodeChanged(view: HomeView, code: String) = view.copy(signIn = view.signIn.copy(code = code, failure = null))

    fun recoveryStarted(view: HomeView): HomeView {
        storeAddress(view)
        return view.copy(signIn = view.signIn.copy(isRunning = true, failure = null))
    }

    /** Unlike after a sign-in, the code stays after a failure or a cancellation. */
    fun recoveryFinished(view: HomeView, result: SignInResult): HomeView {
        val form = view.signIn.copy(isRunning = false)
        return when (result) {
            SignInResult.SignedIn -> signInFinished(view, result)
            SignInResult.Cancelled -> view.copy(signIn = form)
            is SignInResult.Failed -> view.copy(signIn = form.copy(failure = result.failure))
        }
    }

    // --- Account ---

    fun overviewLoaded(view: HomeView, result: AccountResult<Overview>): HomeView =
        afterAccountRequest(view, result) { view.copy(account = AccountView(overview = it)) }

    /** Another device is signed out: the list is loaded again. */
    fun deviceSignedOut(view: HomeView, result: AccountResult<Unit>): HomeView =
        afterAccountRequest(view, result) { refresh(view.copy(account = view.account.copy(failure = null))) }

    /** This device is signed out. */
    fun signedOut(view: HomeView, result: AccountResult<Unit>): HomeView =
        if (result is AccountResult.Failed && !isSignedIn()) {
            withoutSession(view, reason = result.failure) // signed out, but the Items could not be deleted
        } else {
            afterAccountRequest(view, result) { withoutSession(view, reason = null) }
        }

    /** After a Sync: it also notices that the Session ended. */
    fun syncFinished(view: HomeView): HomeView =
        if (view.isSignedIn && !isSignedIn()) withoutSession(view, reason = Failure.SessionEnded) else view

    private fun <T> afterAccountRequest(view: HomeView, result: AccountResult<T>, onOk: (T) -> HomeView): HomeView = when (result) {
        is AccountResult.Ok -> onOk(result.value)
        AccountResult.SessionEnded -> withoutSession(view, reason = Failure.SessionEnded)
        is AccountResult.Failed -> view.copy(account = view.account.copy(failure = result.failure))
    }

    private fun withoutSession(view: HomeView, reason: Failure?) =
        view.copy(isSignedIn = isSignedIn(), account = AccountView(), signIn = SignInForm(failure = reason))

    private fun isSignedIn() = sessions.read() != null

    private fun storeAddress(view: HomeView) {
        view.address?.let(addresses::write)
    }
}
