package mhc.privatecloud.logic

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlin.time.Duration.Companion.minutes

/** What the device says after it asked for biometrics or its screen lock. */
sealed interface PresenceAnswer {
    data object Confirmed : PresenceAnswer

    /** The User closed the dialog of the device. */
    data object Cancelled : PresenceAnswer
    data class Failed(val failure: Failure) : PresenceAnswer
}

/** Port to the biometrics and the screen lock of the device. */
fun interface PresenceCheck {
    suspend fun ask(): PresenceAnswer
}

data class PageLockView(
    val isOpen: Boolean = false,
    /** It was open once, so the page can hold input that must stay while it is locked again. */
    val wasOpened: Boolean = false,
    /** The dialog of the device is open. */
    val isAsking: Boolean = false,
    val failure: Failure? = null,
)

/**
 * The lock of a page with critical settings (docs/design.md). One object belongs to one visit of the page. A short absence
 * keeps the page open, because the User may need the password manager.
 */
class PageLock(
    private val presence: PresenceCheck,
    /** Must also count while the device sleeps, and never go back. */
    private val elapsedMilliseconds: () -> Long,
) {
    private val mutableView = MutableStateFlow(PageLockView())
    val view: StateFlow<PageLockView> = mutableView.asStateFlow()
    private var hiddenSince: Long? = null

    /** Asks the device. Without a confirmation the page stays locked. */
    suspend fun unlock() {
        val before = mutableView.getAndUpdate { if (it.isOpen) it else it.copy(isAsking = true) }
        if (before.isOpen || before.isAsking) return
        try {
            val answer = presence.ask()
            mutableView.update {
                when (answer) {
                    PresenceAnswer.Confirmed -> it.copy(isOpen = true, wasOpened = true, failure = null)
                    PresenceAnswer.Cancelled -> it.copy(failure = null)
                    is PresenceAnswer.Failed -> it.copy(failure = answer.failure)
                }
            }
        } finally {
            mutableView.update { it.copy(isAsking = false) }
        }
    }

    fun appHidden() {
        hiddenSince = elapsedMilliseconds()
    }

    fun appShown() {
        val since = hiddenSince ?: return
        hiddenSince = null
        if (elapsedMilliseconds() - since > LONGEST_ABSENCE) mutableView.update { it.copy(isOpen = false) }
    }

    private companion object {
        val LONGEST_ABSENCE = 5.minutes.inWholeMilliseconds
    }
}
