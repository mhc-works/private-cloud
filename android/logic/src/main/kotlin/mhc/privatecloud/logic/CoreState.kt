package mhc.privatecloud.logic

import mhc.privatecloud.api.models.CoreStatus
import mhc.privatecloud.api.models.DatabaseStatus
import mhc.privatecloud.api.models.SetupStatus

/** What the home screen knows about the Core. */
sealed interface CoreState {
    /** The App does not know an address yet. */
    data object NoAddress : CoreState
    data object Loading : CoreState

    /** Core and database work. `isSetupOpen`: there is no User yet. */
    data class Ok(val isSetupOpen: Boolean) : CoreState

    /** The Core answers, but not everything works. */
    data class Degraded(val isDatabaseReachable: Boolean) : CoreState
    data class Unreachable(val failure: Failure) : CoreState
}

/** Asks the Core for its status (`GET /status`). */
suspend fun coreState(core: CoreConnection): CoreState = when (val answer = core.request { it.getStatus() }) {
    is CoreAnswer.Ok -> {
        val isDatabaseReachable = answer.value.database == DatabaseStatus.REACHABLE
        if (answer.value.status == CoreStatus.OK && isDatabaseReachable) {
            CoreState.Ok(isSetupOpen = answer.value.setup == SetupStatus.OPEN)
        } else {
            CoreState.Degraded(isDatabaseReachable)
        }
    }
    is CoreAnswer.Failed -> CoreState.Unreachable(answer.failure)
}
