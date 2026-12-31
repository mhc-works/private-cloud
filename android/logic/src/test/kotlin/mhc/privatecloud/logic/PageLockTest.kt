package mhc.privatecloud.logic

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class PageLockTest {
    private var answer: PresenceAnswer = PresenceAnswer.Confirmed
    private var questionCount = 0
    private var now = 1_000L
    private val lock = PageLock(
        presence = {
            questionCount++
            answer
        },
        elapsedMilliseconds = { now },
    )

    private fun leaveAppFor(milliseconds: Long) {
        lock.appHidden()
        now += milliseconds
        lock.appShown()
    }

    @Test
    fun `the page is locked until the device confirms, and then asks no more`() = runBlocking {
        assertEquals(PageLockView(), lock.view.value)
        lock.unlock()
        lock.unlock()
        assertEquals(PageLockView(isOpen = true, wasOpened = true), lock.view.value)
        assertEquals(1, questionCount)
    }

    @Test
    fun `cancelling leaves the page locked without a failure`() = runBlocking {
        answer = PresenceAnswer.Failed(Failure.PresenceNotChecked)
        lock.unlock()
        answer = PresenceAnswer.Cancelled
        lock.unlock()
        assertEquals(PageLockView(), lock.view.value)
    }

    @Test
    fun `without a screen lock the page stays locked and says why, until the User tries again`() = runBlocking {
        answer = PresenceAnswer.Failed(Failure.ScreenLockMissing)
        lock.unlock()
        assertEquals(PageLockView(failure = Failure.ScreenLockMissing), lock.view.value)

        answer = PresenceAnswer.Confirmed
        lock.unlock()
        assertEquals(PageLockView(isOpen = true, wasOpened = true), lock.view.value)
    }

    @Test
    fun `only an absence of more than 5 minutes locks the page again`() = runBlocking {
        lock.unlock()
        leaveAppFor(5 * 60_000L)
        leaveAppFor(5 * 60_000L)
        assertTrue(lock.view.value.isOpen, "two short absences do not add up")

        leaveAppFor(5 * 60_000L + 1)
        assertEquals(PageLockView(isOpen = false, wasOpened = true), lock.view.value)

        lock.unlock()
        assertTrue(lock.view.value.isOpen)
        assertEquals(2, questionCount)
    }

    @Test
    fun `an absence never opens the page`() {
        lock.appShown()
        leaveAppFor(1)
        assertFalse(lock.view.value.isOpen)
    }

    @Test
    fun `the device asks once at a time, and again after an interruption`() = runBlocking {
        val dialog = CompletableDeferred<PresenceAnswer>()
        var dialogCount = 0
        val lock = PageLock(
            presence = {
                dialogCount++
                dialog.await()
            },
            elapsedMilliseconds = { now },
        )
        val interrupted = async { lock.unlock() }
        lock.view.first { it.isAsking }
        lock.unlock()
        assertEquals(1, dialogCount)

        interrupted.cancelAndJoin()
        assertEquals(PageLockView(), lock.view.value)
        dialog.complete(PresenceAnswer.Confirmed)
        lock.unlock()
        assertTrue(lock.view.value.isOpen)
    }
}
