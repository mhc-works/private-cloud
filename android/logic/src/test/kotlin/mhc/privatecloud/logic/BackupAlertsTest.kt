package mhc.privatecloud.logic

import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import java.time.Duration
import java.time.Instant
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The messages about the Backup, against a real HTTP server as the Core, with a clock that the test sets. */
class BackupAlertsTest {
    private val server = MockWebServer().apply { start() }
    private val start = Instant.parse("2026-03-01T00:00:00Z")
    private var now = start
    private var stored: String? = null
    private val memory = object : AlertStore {
        override fun read() = stored
        override fun write(text: String?) {
            stored = text
        }
    }
    private val device = MemorySessionStore("my-token")
    private var areAllowed = true
    private val shown = mutableListOf<BackupAlert>()
    private val notifier = object : AlertNotifier {
        override fun show(alert: BackupAlert) = areAllowed.also { if (it) shown += alert }
        override fun withdrawAll() = shown.clear()
    }
    private val sessions = AlertSessionStore(device, memory, notifier)
    private val alerts = BackupAlerts(sessions, memory, notifier, { now })

    private val tooOld = BackupAlert(AlertKind.BACKUP_TOO_OLD)
    private val diskFailed = BackupAlert(AlertKind.BACKUP_FAILED, BackupTarget.DISK)
    private val diskTrialFailed = BackupAlert(AlertKind.TRIAL_FAILED, BackupTarget.DISK)

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun target(lastSuccess: Instant? = start, error: String? = null, trialError: String? = null): String {
        val success = lastSuccess?.let { "\"$it\"" }
        return """{"last_run_at":$success,"last_success_at":$success,"error":${error?.let { "\"$it\"" }},
            "last_trial_at":null,"last_trial_success_at":null,"trial_error":${trialError?.let { "\"$it\"" }}}"""
    }

    private fun backup(
        disk: String = target(),
        s3: String = target(lastSuccess = null),
        enabled: Boolean = true,
        interval: String = "daily",
        usesProvider: Boolean = false,
        isRunning: Boolean = false,
    ) = jsonResponse(
        """{"settings":{"enabled":$enabled,"interval":"$interval","start_time":"01:00","time_zone":"UTC","keep_days":7,
            "keep_weeks":4,"keep_months":6,"disk_enabled":true,"s3_enabled":$usesProvider},"password":"in_use",
            "disk_configured":true,"is_running":$isRunning,"disk":$disk,"s3":$s3,"provider":null,"provider_check":null}""",
    )

    private val unreachable get() = MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST)

    /** The device looks at the Backup [after] the start, and the Core answers [answer]. Returns what is new. */
    private fun check(answer: MockResponse, after: Duration = Duration.ZERO): List<BackupAlert> = runBlocking {
        now = start + after
        shown.clear()
        server.enqueue(answer)
        alerts.check(server.connection())
        shown.toList()
    }

    private fun hours(count: Long) = Duration.ofHours(count)
    private fun days(count: Long) = Duration.ofDays(count)

    @Test
    fun `a Backup older than two days is reported`() {
        assertEquals(emptyList(), check(backup(), hours(48)))
        assertEquals(listOf(tooOld), check(backup(), hours(49)))
    }

    @Test
    fun `a short interval still waits two days, a weekly one two weeks`() {
        assertEquals(emptyList(), check(backup(interval = "every_6_hours"), hours(47)))
        assertEquals(emptyList(), check(backup(interval = "weekly"), days(14)))
        assertEquals(listOf(tooOld), check(backup(interval = "weekly"), days(15)))
    }

    @Test
    fun `the newest success of the targets that are on counts`() {
        val newer = target(lastSuccess = start + days(3))
        assertEquals(emptyList(), check(backup(s3 = newer, usesProvider = true), days(4)))
        // The provider is off, so its Backup says nothing.
        assertEquals(listOf(tooOld), check(backup(s3 = newer), days(4)))
    }

    @Test
    fun `without a success the age counts from when the device saw the Backup on`() {
        val never = backup(disk = target(lastSuccess = null))
        assertEquals(emptyList(), check(backup(enabled = false), days(1)))
        assertEquals(emptyList(), check(never, days(10)))
        assertEquals(emptyList(), check(never, days(12)))
        assertEquals(listOf(tooOld), check(never, days(13)))
    }

    @Test
    fun `after another disk the age still counts from the last success that the device saw`() {
        check(backup())
        assertEquals(listOf(tooOld), check(backup(disk = target(lastSuccess = null)), days(3)))
    }

    @Test
    fun `without an answer of the Core the last known state counts`() {
        assertEquals(emptyList(), check(backup()))
        assertEquals(emptyList(), check(unreachable, days(1)))
        assertEquals(listOf(tooOld), check(unreachable, days(3)))
        assertEquals(emptyList(), check(errorResponse("unavailable", 503), days(4)))
        assertEquals(emptyList(), check(proxyResponse(502), days(5)))
    }

    @Test
    fun `without an answer before there is nothing to report`() {
        assertEquals(emptyList(), check(unreachable, days(30)))
    }

    @Test
    fun `a failed Backup and a failed trial restore give one message each, and only once`() {
        val failed = backup(disk = target(error = "disk_missing", trialError = "not_restorable"))
        assertEquals(listOf(diskFailed, diskTrialFailed), check(failed))
        assertEquals(emptyList(), check(failed, days(1)))
        assertEquals(emptyList(), check(unreachable, days(1)))
    }

    @Test
    fun `each target has its own messages`() {
        val both = backup(disk = target(error = "disk_missing"), s3 = target(error = "target_failed"), usesProvider = true)
        assertEquals(listOf(diskFailed, BackupAlert(AlertKind.BACKUP_FAILED, BackupTarget.PROVIDER)), check(both))
    }

    @Test
    fun `an old Backup stays one disturbance`() {
        assertEquals(listOf(tooOld), check(backup(), days(3)))
        assertEquals(emptyList(), check(backup(), days(4)))
        assertEquals(emptyList(), check(unreachable, days(30)))
    }

    @Test
    fun `a disturbance is reported again after it was solved and returns`() {
        assertEquals(listOf(diskFailed), check(backup(disk = target(error = "disk_missing"))))
        assertEquals(emptyList(), check(backup()))
        assertEquals(listOf(diskFailed), check(backup(disk = target(error = "disk_missing"))))
        assertEquals(listOf(tooOld), check(backup(), days(3)))
        assertEquals(emptyList(), check(backup(disk = target(lastSuccess = start + days(3))), days(3)))
        assertEquals(listOf(tooOld), check(backup(disk = target(lastSuccess = start + days(3))), days(6)))
    }

    @Test
    fun `another way of failing is reported, the same ones again are not`() {
        val missing = backup(disk = target(error = "disk_missing"))
        val full = backup(disk = target(error = "disk_full"))
        assertEquals(listOf(diskFailed), check(missing))
        assertEquals(listOf(diskFailed), check(full))
        assertEquals(emptyList(), check(missing))
        assertEquals(emptyList(), check(full))
    }

    @Test
    fun `a trial restore that goes on is no disturbance`() {
        val running = backup(disk = target(trialError = "interrupted"), isRunning = true)
        assertEquals(emptyList(), check(running))
        assertEquals(listOf(diskTrialFailed), check(backup(disk = target(trialError = "interrupted"))))
    }

    @Test
    fun `a Backup that is off gives no message and forgets what was reported`() {
        val failed = backup(disk = target(error = "disk_missing"))
        assertEquals(listOf(diskFailed), check(failed))
        val off = backup(disk = target(error = "disk_missing"), enabled = false)
        assertEquals(emptyList(), check(off, days(10)))
        assertEquals(emptyList(), check(unreachable, days(20)))
        assertEquals(listOf(diskFailed), check(failed))
    }

    @Test
    fun `a message that the device does not let show comes once it may`() {
        areAllowed = false
        val failed = backup(disk = target(error = "disk_missing"))
        assertEquals(emptyList(), check(failed))
        areAllowed = true
        assertEquals(listOf(diskFailed), check(failed))
    }

    @Test
    fun `everybody but the Admin gets no message and asks only once`() {
        assertEquals(emptyList(), check(errorResponse("admin_only", 403), days(30)))
        runBlocking { alerts.check(server.connection()) }
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `the memory holds no token and goes with the sign-out, and so do the messages`() {
        assertEquals(listOf(diskFailed), check(backup(disk = target(error = "disk_missing"))))
        assertFalse("my-token" in checkNotNull(stored))
        sessions.clear()
        assertEquals(emptyList(), shown)
        assertNull(stored)
        runBlocking { alerts.check(server.connection()) }
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `an ended Session deletes the memory like the token`() {
        check(backup())
        assertEquals(emptyList(), check(errorResponse("not_signed_in", 401), days(30)))
        assertNull(device.read())
        assertNull(stored)
    }

    @Test
    fun `a new Session starts without the memory of the former one`() {
        check(backup())
        sessions.write("new-token")
        assertNull(stored)
        assertEquals(emptyList(), check(unreachable, days(30)))
        // Even a memory that stayed behind says nothing about another Session.
        check(backup())
        device.token = "third-token"
        assertEquals(emptyList(), check(unreachable, days(30)))
    }

    @Test
    fun `the page refreshes the state and leaves the message to the check`() {
        val control = BackupControl(server.connection(), sessions, alerts::remember)
        server.enqueue(backup(disk = target(error = "disk_missing")))
        runBlocking { control.load() }
        assertNotNull(stored)
        assertEquals(emptyList(), shown)
        assertEquals(listOf(diskFailed), check(unreachable))
    }

    @Test
    fun `a disturbance that the page saw solved is reported when it returns`() {
        val failed = backup(disk = target(error = "disk_missing"))
        assertEquals(listOf(diskFailed), check(failed))
        server.enqueue(backup())
        runBlocking { BackupControl(server.connection(), sessions, alerts::remember).load() }
        assertEquals(listOf(diskFailed), check(failed))
    }

    @Test
    fun `a memory that cannot be read counts as none`() {
        stored = "not a memory"
        assertTrue(check(unreachable, days(30)).isEmpty())
        assertEquals(listOf(tooOld), check(backup(), days(30)))
    }
}
