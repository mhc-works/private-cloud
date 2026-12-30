package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import mhc.privatecloud.api.models.ErrorCode
import java.time.OffsetDateTime
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The flow of the home screen at its interface; both stores are kept in memory. */
class HomeFlowTest {
    private val defaultAddress = address("default.example.org")
    private val otherAddress = address("core.example.org")
    private val addresses = MemoryAddressStore()
    private val sessions = MemorySessionStore()
    private val flow = flow(defaultAddress)

    private val setupOpen = CoreState.Ok(isSetupOpen = true)
    private val setupCompleted = CoreState.Ok(isSetupOpen = false)
    private val failure = Failure.Unreachable(TEST_ADDRESS)
    private val overview = Overview(
        userName = "Alex",
        isAdmin = true,
        devices = listOf(Device("s-1", "Pixel", OffsetDateTime.parse("2026-11-14T09:30:00Z"), isCurrent = true)),
    )

    private fun flow(defaultAddress: CoreAddress?) = HomeFlow(addresses, sessions, defaultAddress) { setupCompleted }

    private fun loaded(state: CoreState) = flow.loaded(flow.start(), state)

    private fun signedIn(): HomeView {
        addresses.address = defaultAddress
        sessions.token = "token"
        return flow.overviewLoaded(loaded(setupCompleted), AccountResult.Ok(overview))
    }

    // --- Address of the Core ---

    @Test
    fun `the start uses the stored address, otherwise the default`() {
        assertEquals(defaultAddress, flow.start().address)

        addresses.address = otherAddress
        val view = flow.start()
        assertEquals(otherAddress, view.address)
        assertEquals("core.example.org", view.addressInput)
        assertEquals(CoreState.Loading, view.state)
        assertNull(view.addressProblem)
    }

    @Test
    fun `without a stored address and a default the App asks for an address`() {
        val flowWithoutDefault = flow(defaultAddress = null)
        val view = flowWithoutDefault.start()

        assertNull(view.address)
        assertEquals("", view.addressInput)
        assertEquals(CoreState.NoAddress, view.state)
        assertEquals(HomeSection.NONE, view.section)
        assertEquals(CoreState.NoAddress, runBlocking { flowWithoutDefault.load(view.address) })
        assertEquals(view, flowWithoutDefault.useDefaultAddress(view, waitingCount = 0))

        val saved = flowWithoutDefault.saveAddress(flowWithoutDefault.addressChanged(view, "core.example.org"), waitingCount = 0)
        assertEquals(otherAddress, saved.address)
    }

    @Test
    fun `a valid address is stored in its normal form and checked`() {
        val before = flow.start()
        val view = flow.saveAddress(flow.addressChanged(before, " https://Core.Example.org/ "), waitingCount = 0)

        assertEquals(otherAddress, addresses.address)
        assertEquals(otherAddress, view.address)
        assertEquals("core.example.org", view.addressInput)
        assertNull(view.addressProblem)
        assertEquals(before.refreshCount + 1, view.refreshCount)
    }

    @Test
    fun `an invalid address names the problem and stores nothing`() {
        val view = flow.saveAddress(flow.addressChanged(flow.start(), "http://core.example.org"), waitingCount = 0)

        assertNull(addresses.address)
        assertEquals(defaultAddress, view.address)
        assertEquals("http://core.example.org", view.addressInput)
        assertEquals(AddressProblem.NOT_ENCRYPTED, view.addressProblem)
        assertNull(flow.addressChanged(view, "x.example.org").addressProblem)
    }

    @Test
    fun `the default address replaces the stored one`() {
        addresses.address = otherAddress
        val invalid = flow.saveAddress(flow.addressChanged(flow.start(), "broken/path"), waitingCount = 0)
        val view = flow.useDefaultAddress(invalid, waitingCount = 0)

        assertEquals(defaultAddress, addresses.address)
        assertEquals(defaultAddress, view.address)
        assertEquals("default.example.org", view.addressInput)
        assertNull(view.addressProblem)
    }

    // --- The token never goes to another host ---

    @Test
    fun `another address forgets the Session of the previous Core`() {
        val view = flow.saveAddress(flow.addressChanged(signedIn(), "core.example.org"), waitingCount = 0)

        assertNull(sessions.token)
        assertEquals(HomeSection.SIGN_IN, flow.loaded(view, setupCompleted).section)
        assertEquals(AccountView(), view.account)
    }

    @Test
    fun `another address warns first if changes still wait for the Sync`() {
        val typed = flow.addressChanged(signedIn(), "core.example.org")
        val warned = flow.saveAddress(typed, waitingCount = 2)

        assertEquals(typed.copy(addressWarning = 2), warned)
        assertEquals("token", sessions.token)
        assertEquals(typed, flow.addressChanged(warned, typed.addressInput), "the User keeps the old address")

        val agreed = flow.saveAddress(warned, waitingCount = 2)
        assertEquals(otherAddress, agreed.address)
        assertNull(agreed.addressWarning)
        assertNull(sessions.token)
        assertNull(flow.useDefaultAddress(signedIn(), waitingCount = 2).addressWarning, "the same address deletes nothing")
    }

    @Test
    fun `the same address keeps the Session`() {
        val view = flow.useDefaultAddress(signedIn(), waitingCount = 0)

        assertEquals("token", sessions.token)
        assertTrue(view.isSignedIn)
    }

    // An update of the App can bring another default address.
    @Test
    fun `a new default address does not get the Session of the old one`() {
        flow.signInStarted(loaded(setupCompleted))
        sessions.token = "token"

        val view = flow(defaultAddress = otherAddress).start()

        assertEquals(defaultAddress, view.address)
        assertTrue(view.isSignedIn)
    }

    @Test
    fun `a Session without a stored address is forgotten`() {
        sessions.token = "token"

        assertEquals(false, flow.start().isSignedIn)
        assertNull(sessions.token)
    }

    // Otherwise the Session of the old address would arrive after the change.
    @Test
    fun `the address cannot change while a passkey is in use`() {
        val started = listOf(
            flow.setupStarted(loaded(setupOpen)),
            flow.signInStarted(loaded(setupCompleted)),
            flow.recoveryStarted(loaded(setupCompleted)),
        )
        for (view in started.map { flow.addressChanged(it, "core.example.org") }) {
            assertEquals(view, flow.saveAddress(view, waitingCount = 0))
            assertEquals(view, flow.useDefaultAddress(view, waitingCount = 0))
        }
        assertEquals(defaultAddress, addresses.address)
    }

    // --- State and section ---

    @Test
    fun `refreshing loads the state again`() {
        val before = flow.start()
        assertEquals(before.refreshCount + 1, flow.refresh(before).refreshCount)
        assertEquals(CoreState.Loading, flow.loading(loaded(setupCompleted)).state)
        assertEquals(setupCompleted, runBlocking { flow.load(before.address) })
    }

    @Test
    fun `without a Session the state of the Core decides the section`() {
        assertEquals(HomeSection.NONE, flow.start().section)
        assertEquals(HomeSection.SETUP, loaded(setupOpen).section)
        assertEquals(HomeSection.SIGN_IN, loaded(setupCompleted).section)
        assertEquals(HomeSection.NONE, loaded(CoreState.Degraded(isDatabaseReachable = false)).section)
        assertEquals(HomeSection.NONE, loaded(CoreState.Unreachable(failure)).section)
    }

    @Test
    fun `with a Session the account stays, also without an answer of the Core`() {
        val view = signedIn()
        for (state in listOf(CoreState.Loading, CoreState.Unreachable(failure), setupOpen)) {
            assertEquals(HomeSection.ACCOUNT, flow.loaded(view, state).section)
        }
    }

    // --- Setup ---

    @Test
    fun `a completed Setup leads to the account and forgets the code`() {
        val typed = flow.setupCodeChanged(flow.setupNameChanged(loaded(setupOpen), "Alex"), "abcd")
        val started = flow.setupStarted(typed)
        assertEquals(SetupForm(name = "Alex", code = "abcd", isRunning = true), started.setup)

        sessions.token = "token"
        val view = flow.setupFinished(started, SignInResult.SignedIn)

        assertEquals(HomeSection.ACCOUNT, view.section)
        assertEquals(SetupForm(name = "Alex"), view.setup)
    }

    @Test
    fun `signing out after the Setup leads to the sign-in, not to the Setup again`() {
        val started = flow.setupStarted(loaded(setupOpen))
        sessions.token = "token"
        val finished = flow.setupFinished(started, SignInResult.SignedIn)
        assertEquals(started.refreshCount + 1, finished.refreshCount)

        val account = flow.loaded(finished, runBlocking { flow.load(finished.address) })
        sessions.token = null
        assertEquals(HomeSection.SIGN_IN, flow.signedOut(account, AccountResult.Ok(Unit)).section)
    }

    @Test
    fun `a failed Setup shows the failure and loads the state again`() {
        val started = flow.setupStarted(loaded(setupOpen))
        val view = flow.setupFinished(started, SignInResult.Failed(Failure.Rejected(ErrorCode.INVALID_CODE)))

        assertEquals(HomeSection.SETUP, view.section)
        assertEquals(SetupForm(failure = Failure.Rejected(ErrorCode.INVALID_CODE)), view.setup)
        assertEquals(started.refreshCount + 1, view.refreshCount)
        assertNull(flow.setupNameChanged(view, "Alex").setup.failure)
        assertNull(flow.setupCodeChanged(view, "abcd").setup.failure)
    }

    @Test
    fun `cancelling the Setup changes nothing`() {
        val before = flow.setupCodeChanged(loaded(setupOpen), "abcd")
        assertEquals(before, flow.setupFinished(flow.setupStarted(before), SignInResult.Cancelled))
    }

    // --- Sign-in ---

    @Test
    fun `the sign-in leads to the account`() {
        val started = flow.signInStarted(loaded(setupCompleted))
        assertTrue(started.signIn.isRunning)

        sessions.token = "token"
        val view = flow.signInFinished(started, SignInResult.SignedIn)

        assertEquals(HomeSection.ACCOUNT, view.section)
        assertEquals(SignInForm(), view.signIn)
    }

    @Test
    fun `a failed sign-in shows the failure, a cancelled one nothing`() {
        val before = loaded(setupCompleted)
        val view = flow.signInFinished(flow.signInStarted(before), SignInResult.Failed(failure))

        assertEquals(HomeSection.SIGN_IN, view.section)
        assertEquals(SignInForm(failure = failure), view.signIn)
        assertEquals(before, flow.signInFinished(flow.signInStarted(before), SignInResult.Cancelled))
    }

    // --- Account ---

    @Test
    fun `the account shows the User and the devices`() {
        assertEquals(AccountView(overview = overview), signedIn().account)
    }

    @Test
    fun `an ended Session leads to the sign-in with a reason`() {
        val before = signedIn()
        sessions.token = null // the Account forgot the token

        val views = listOf(
            flow.overviewLoaded(before, AccountResult.SessionEnded),
            flow.deviceSignedOut(before, AccountResult.SessionEnded),
            flow.signedOut(before, AccountResult.SessionEnded),
        )
        for (view in views) {
            assertEquals(HomeSection.SIGN_IN, view.section)
            assertEquals(AccountView(), view.account)
            assertEquals(Failure.SessionEnded, view.signIn.failure)
        }
    }

    @Test
    fun `a Sync that finds the Session ended leads to the sign-in`() {
        val before = signedIn()
        assertEquals(before, flow.syncFinished(before))

        sessions.token = null
        val view = flow.syncFinished(before)
        assertEquals(HomeSection.SIGN_IN, flow.loaded(view, setupCompleted).section)
        assertEquals(Failure.SessionEnded, view.signIn.failure)
        assertEquals(view, flow.syncFinished(view))
    }

    @Test
    fun `without a connection the device stays signed in`() {
        val before = signedIn()
        val views = listOf(
            flow.overviewLoaded(before, AccountResult.Failed(failure)),
            flow.deviceSignedOut(before, AccountResult.Failed(failure)),
            flow.signedOut(before, AccountResult.Failed(failure)),
        )
        for (view in views) {
            assertEquals(HomeSection.ACCOUNT, view.section)
            assertEquals(AccountView(overview = overview, failure = failure), view.account)
        }
    }

    @Test
    fun `signing out another device loads the list again`() {
        val before = signedIn()
        val view = flow.deviceSignedOut(before, AccountResult.Ok(Unit))

        assertEquals(before.refreshCount + 1, view.refreshCount)
        assertEquals(HomeSection.ACCOUNT, view.section)
    }

    @Test
    fun `signing out leads to the sign-in without a reason`() {
        val before = signedIn()
        sessions.token = null
        val view = flow.signedOut(before, AccountResult.Ok(Unit))

        assertEquals(HomeSection.SIGN_IN, view.section)
        assertEquals(AccountView(), view.account)
        assertNull(view.signIn.failure)
    }

    @Test
    fun `signing out says if the Items stayed on the device`() {
        val before = signedIn()
        sessions.token = null
        val view = flow.signedOut(before, AccountResult.Failed(Failure.StorageFailed))

        assertEquals(HomeSection.SIGN_IN, view.section)
        assertEquals(Failure.StorageFailed, view.signIn.failure)
    }

    // --- Recovery ---

    private fun recoveryTyped() = flow.recoveryCodeChanged(flow.recoveryOpened(loaded(setupCompleted)), "abcd-efgh")

    @Test
    fun `a completed recovery leads to the account and forgets the code`() {
        val started = flow.recoveryStarted(recoveryTyped())
        assertEquals(SignInForm(isRunning = true, code = "abcd-efgh", isRecovering = true), started.signIn)

        sessions.token = "new-token"
        val view = flow.recoveryFinished(started, SignInResult.SignedIn)

        assertEquals(HomeSection.ACCOUNT, view.section)
        assertEquals(SignInForm(), view.signIn)
    }

    @Test
    fun `a failed recovery shows the failure and keeps the code`() {
        val view = flow.recoveryFinished(flow.recoveryStarted(recoveryTyped()), SignInResult.Failed(failure))

        assertEquals(HomeSection.SIGN_IN, view.section)
        assertEquals(SignInForm(failure = failure, code = "abcd-efgh", isRecovering = true), view.signIn)
        assertNull(flow.recoveryCodeChanged(view, "BBBB").signIn.failure)
    }

    @Test
    fun `cancelling the recovery changes nothing`() {
        val before = recoveryTyped()
        assertEquals(before, flow.recoveryFinished(flow.recoveryStarted(before), SignInResult.Cancelled))
    }
}
