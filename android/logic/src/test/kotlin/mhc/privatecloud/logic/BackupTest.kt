package mhc.privatecloud.logic

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mhc.privatecloud.api.models.BackupDiskError
import mhc.privatecloud.api.models.BackupDiskProblem
import mhc.privatecloud.api.models.BackupInterval
import mhc.privatecloud.api.models.BackupPasswordState
import mhc.privatecloud.api.models.ErrorCode
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.mockwebserver.SocketPolicy
import java.time.ZoneId
import java.util.Collections
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The page "Backup" of the Admin, against a real HTTP server as the Core. */
class BackupTest {
    private data class Sent(val line: String, val body: String, val authorization: String?)

    /** Without an entry the Core answers 204. */
    private val answers = Collections.synchronizedMap(mutableMapOf<String, MockResponse>())
    private val requests = Collections.synchronizedList(mutableListOf<Sent>())
    private val server = MockWebServer().apply {
        dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                requests += Sent(request.line(), request.body.readUtf8(), request.getHeader("Authorization"))
                return answers[request.line()] ?: MockResponse().setResponseCode(204)
            }
        }
        start()
    }
    private val sessions = MemorySessionStore("my-token")
    private val answerLost = MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST)

    init {
        answers[GET] = backupResponse()
    }

    @AfterTest
    fun stopServer() = server.shutdown()

    private fun backupResponse(
        enabled: Boolean = false,
        timeZone: String = "UTC",
        diskEnabled: Boolean = false,
        s3Enabled: Boolean = false,
        isRunning: Boolean = false,
        providerCheck: String = "null",
        disk: String = target(),
        password: String = "confirmed",
        diskConfigured: Boolean = true,
        diskChoice: String? = null,
    ) = jsonResponse(
        """{"settings":${settings(enabled, timeZone, diskEnabled, s3Enabled)},"password":"$password","disk_configured":$diskConfigured,
            ${diskChoice?.let { """"disk_choice":$it,""" }.orEmpty()}
            "is_running":$isRunning,"disk":$disk,"s3":${target()},"provider":null,"provider_check":$providerCheck}""",
    )

    private fun settings(
        enabled: Boolean,
        timeZone: String,
        diskEnabled: Boolean,
        s3Enabled: Boolean = false,
        schedule: String = """"interval":"daily","start_time":"01:00","keep_days":7,"keep_weeks":4,"keep_months":6""",
    ) = """{"enabled":$enabled,"time_zone":"$timeZone",$schedule,"disk_enabled":$diskEnabled,"s3_enabled":$s3Enabled}"""

    private fun target(lastSuccess: String = "null", error: String = "null", trialError: String = "null") =
        """{"last_run_at":$lastSuccess,"last_success_at":$lastSuccess,"error":$error,
            "last_trial_at":null,"last_trial_success_at":null,"trial_error":$trialError}"""

    private fun check(state: String) = """{"state":"$state","error":null,"keeps_versions":null,"key_deletes_versions":null}"""

    private fun diskChoice(isChosen: Boolean = false, isPending: Boolean = false, error: String = "null") =
        """{"disks":[{"id":"disk-1","name":"Backup","bytes":4000000000000,"file_system":"ext4","problem":null},
            {"id":"1234","name":"Stick","bytes":8000000000,"file_system":"exfat","problem":"not_ext4"}],
            "chosen":${if (isChosen) """{"id":"disk-1","name":"Backup","is_connected":true,"free_bytes":5}""" else "null"},
            "is_pending":$isPending,"error":$error}"""

    private fun control(zone: String = "Europe/Berlin") = BackupControl(server.connection(), sessions) { ZoneId.of(zone) }

    private suspend fun loadedControl(zone: String = "Europe/Berlin") = control(zone).also { it.load() }

    private fun sent(line: String): Map<String, JsonElement>? =
        requests.lastOrNull { it.line == line }?.let { Json.parseToJsonElement(it.body).jsonObject }

    private fun assertSentSettings(expected: String) =
        assertEquals(Json.parseToJsonElement(expected), sent(PUT_SETTINGS)?.get("settings"))

    @Test
    fun `the page loads the Backup with the Session`() = runBlocking {
        val control = control()
        assertNull(control.view.value.backup)

        control.load()

        assertEquals(BackupPasswordState.CONFIRMED, control.view.value.backup?.password)
        assertEquals(listOf(GET), requests.map { it.line })
        assertEquals("Bearer my-token", requests.single().authorization)
    }

    @Test
    fun `without a connection the last state stays, and the page says why it is old`() = runBlocking {
        val control = loadedControl()
        answers[GET] = answerLost
        control.load()
        assertEquals(Failure.Unreachable(TEST_ADDRESS), control.view.value.loadFailure)
        assertNotNull(control.view.value.backup)

        answers[GET] = backupResponse()
        control.load()
        assertNull(control.view.value.loadFailure)
    }

    @Test
    fun `everybody but the Admin gets a failure and no Backup`() = runBlocking {
        answers[GET] = errorResponse("admin_only", 403)
        val view = loadedControl().view.value
        assertEquals(Failure.Rejected(ErrorCode.ADMIN_ONLY), view.loadFailure)
        assertNull(view.backup)
    }

    @Test
    fun `an ended Session is forgotten`() = runBlocking {
        answers[GET] = errorResponse("not_signed_in", 401)
        assertTrue(loadedControl().view.value.isSessionEnded)
        assertNull(sessions.token)
    }

    @Test
    fun `switching on takes the time zone of the device`() = runBlocking {
        val control = loadedControl()

        assertTrue(control.switchOn(usesDisk = true, usesProvider = false))

        assertEquals(listOf(GET, GET, PUT_SETTINGS, GET), requests.map { it.line })
        assertSentSettings(settings(enabled = true, timeZone = "Europe/Berlin", diskEnabled = true))
    }

    @Test
    fun `a new schedule takes the time zone of the device, other targets keep the stored one`() = runBlocking {
        answers[GET] = backupResponse(enabled = true, timeZone = "Europe/Berlin", diskEnabled = true)
        val control = loadedControl(zone = "Asia/Tokyo")

        assertTrue(control.changeTargets(usesDisk = true, usesProvider = true))
        assertSentSettings(settings(enabled = true, timeZone = "Europe/Berlin", diskEnabled = true, s3Enabled = true))

        assertTrue(control.changeSchedule(BackupInterval.WEEKLY, "23:30", keepDays = 14, keepWeeks = 0, keepMonths = 12))
        val schedule = """"interval":"weekly","start_time":"23:30","keep_days":14,"keep_weeks":0,"keep_months":12"""
        assertSentSettings(settings(enabled = true, timeZone = "Asia/Tokyo", diskEnabled = true, schedule = schedule))
    }

    @Test
    fun `a time zone that the Core does not know has its own failure`() = runBlocking {
        answers[PUT_SETTINGS] = errorResponse("invalid_input", 400)
        val control = loadedControl(zone = "GMT+1")
        assertFalse(control.switchOn(usesDisk = true, usesProvider = false))
        assertEquals(Failure.UnknownTimeZone("GMT+01:00"), control.view.value.failure)
    }

    @Test
    fun `a Backup that is on keeps a target`() = runBlocking {
        answers[GET] = backupResponse(enabled = true, diskEnabled = true)
        val control = loadedControl()
        assertFalse(control.changeTargets(usesDisk = false, usesProvider = false))
        assertEquals(Failure.BackupTargetMissing, control.view.value.failure)
        assertNull(sent(PUT_SETTINGS))
    }

    @Test
    fun `a failure stays until the next action, also when the page loads again`() = runBlocking {
        val control = loadedControl()
        answers[RUN] = errorResponse("backup_not_ready", 409)
        assertFalse(control.backUpNow())
        control.load()
        assertEquals(Failure.Rejected(ErrorCode.BACKUP_NOT_READY), control.view.value.failure)

        answers.remove(RUN)
        assertTrue(control.backUpNow())
        assertNull(control.view.value.failure)
    }

    @Test
    fun `backing up now and checking the provider change no settings`() = runBlocking {
        val control = loadedControl()
        assertTrue(control.backUpNow())
        assertTrue(control.checkProvider())
        assertEquals(listOf(GET, RUN, GET, CHECK, GET), requests.map { it.line })
    }

    @Test
    fun `the password is shown until the Admin has stored it`() = runBlocking {
        answers[CREATE] = newPassword
        val control = loadedControl()
        assertTrue(control.createPassword())
        assertEquals("correct-horse", control.view.value.newPassword?.text)
        assertFalse("correct-horse" in control.view.value.toString(), "a log could hold it")

        // Without an answer the password stays, because the Admin may still need it.
        answers[CONFIRM] = answerLost
        assertFalse(control.confirmPassword())
        assertNotNull(control.view.value.newPassword)

        answers.remove(CONFIRM)
        assertTrue(control.confirmPassword())
        assertEquals(PASSWORD_ID, sent(CONFIRM)?.get("password_id")?.jsonPrimitive?.content)
        assertNull(control.view.value.newPassword)
    }

    @Test
    fun `an expired password disappears, and the page asks for another one`() = runBlocking {
        answers[CREATE] = newPassword
        answers[CONFIRM] = errorResponse("backup_not_ready", 409)
        val control = loadedControl()
        control.createPassword()
        assertFalse(control.confirmPassword())
        assertNull(control.view.value.newPassword)
        assertEquals(Failure.BackupPasswordExpired, control.view.value.failure)
    }

    @Test
    fun `after a lost answer the first password counts, also at the second attempt`() = runBlocking {
        answers[GET] = backupResponse(password = "missing")
        answers[CREATE] = newPassword
        answers[CONFIRM] = answerLost
        val control = loadedControl()
        control.createPassword()
        assertFalse(control.confirmPassword())
        assertNotNull(control.view.value.newPassword)

        answers[GET] = backupResponse(password = "confirmed")
        answers[CONFIRM] = errorResponse("backup_not_ready", 409)
        assertTrue(control.confirmPassword())
        assertNull(control.view.value.newPassword)
        assertNull(control.view.value.failure)
    }

    @Test
    fun `settings that another device changed meanwhile stay`() = runBlocking {
        answers[GET] = backupResponse(enabled = true, diskEnabled = true)
        val control = loadedControl()
        answers[GET] = backupResponse(enabled = true, diskEnabled = true, s3Enabled = true)
        assertFalse(control.switchOff())
        assertEquals(Failure.BackupChangedMeanwhile, control.view.value.failure)
        assertNull(sent(PUT_SETTINGS))

        assertTrue(control.switchOff(), "now the Admin has seen them")
    }

    @Test
    fun `the page follows a Backup that is on, because a run starts by itself`() = runBlocking {
        val control = control()
        answers[GET] = backupResponse(enabled = true, diskEnabled = true)
        val watching = async { control.watch(reloadMilliseconds = 10) }
        awaitLoads(3)
        watching.cancelAndJoin()
    }

    @Test
    fun `opening the page asks for a new list of disks and waits for it`() = runBlocking {
        answers[GET] = backupResponse(diskChoice = diskChoice(isPending = true))
        val control = control()
        val watching = async { control.watch(reloadMilliseconds = 10) }
        awaitLoads(5)
        assertEquals(listOf(GET, RELOAD_DISKS, GET, GET), requests.map { it.line }.take(4))

        answers[GET] = backupResponse(diskChoice = diskChoice())
        val backup = control.view.first { it.backup?.diskChoice?.isPending == false }.backup
        assertEquals(listOf(null, BackupDiskProblem.NOT_EXT4), backup?.diskChoice?.disks?.map { it.problem })
        assertEquals(1, requests.count { it.line == RELOAD_DISKS })
        watching.cancelAndJoin()
    }

    @Test
    fun `a Core without a list of disks still works and gets no request for one`() = runBlocking {
        val control = control()
        val watching = async { control.watch(reloadMilliseconds = 10) }
        val backup = control.view.first { it.backup != null }.backup
        delay(200)
        assertNull(backup?.diskChoice)
        assertNull(backup?.diskProblem)
        assertEquals(listOf(GET), requests.map { it.line })
        watching.cancelAndJoin()
    }

    @Test
    fun `the Admin chooses a disk, and one that is gone has its own failure`() = runBlocking {
        val control = loadedControl()
        assertTrue(control.chooseDisk("disk-1"))
        assertEquals("disk-1", sent(PUT_DISK)?.get("id")?.jsonPrimitive?.content)

        answers[PUT_DISK] = errorResponse("invalid_input", 400)
        assertFalse(control.chooseDisk("disk-2"))
        assertEquals(Failure.BackupDiskGone, control.view.value.failure)
    }

    @Test
    fun `the disk can be used only after the Pi has prepared it`() = runBlocking {
        val cases = listOf(
            backupResponse(diskConfigured = false, diskChoice = diskChoice()) to (false to null),
            backupResponse(diskConfigured = false, diskChoice = diskChoice(isPending = true)) to (false to null),
            backupResponse(diskChoice = diskChoice(isChosen = true)) to (true to null),
            backupResponse(diskChoice = diskChoice(isChosen = true, error = "\"not_listed\"")) to (true to BackupDiskError.NOT_LISTED),
            backupResponse(diskConfigured = false, diskChoice = diskChoice(isChosen = true)) to (false to BackupDiskError.NOT_USABLE),
        )
        for ((response, expected) in cases) {
            answers[GET] = response
            val backup = checkNotNull(loadedControl().view.value.backup)
            assertEquals(expected, backup.canUseDisk to backup.diskProblem)
        }
    }

    @Test
    fun `the access to the provider goes to the Core without stray characters`() = runBlocking {
        assertTrue(loadedControl().changeProvider(completeForm))
        val expected = """{"endpoint":"https://s3.example.com","region":"eu-central-1","bucket":"my-backup",
            "folder":"private-cloud","access_key_id":"key-1"}"""
        assertEquals(Json.parseToJsonElement(expected), sent(PUT_PROVIDER)?.get("provider"))
        assertEquals("secret", sent(PUT_PROVIDER)?.get("secret_access_key")?.jsonPrimitive?.content)
    }

    @Test
    fun `the form names the fields that the Core would refuse`() {
        assertTrue(completeForm.isComplete)
        assertFalse(ProviderForm(current = null).isComplete)
        val invalidTexts = mapOf(
            ProviderField.ENDPOINT to listOf("", "http://s3.example.com", "s3.example.com/folder", "s3 example"),
            ProviderField.REGION to listOf("", "eu central"),
            ProviderField.BUCKET to listOf("", "ab", "my/bucket"),
            ProviderField.FOLDER to listOf("", "/private-cloud", "a/../b", "a/b/c/d/e"),
            ProviderField.ACCESS_KEY_ID to listOf("", "key 1"),
            ProviderField.SECRET_ACCESS_KEY to listOf("", "two words", "é"),
        )
        for ((field, texts) in invalidTexts) {
            for (text in texts) {
                val form = completeForm.with(field, text)
                assertEquals(listOf(field), ProviderField.entries.filterNot(form::isValid), "$field: $text")
            }
        }
    }

    @Test
    fun `the form starts with the stored access but never with a secret key`() {
        val stored = ProviderForm(completeForm.provider)
        assertEquals("my-backup", stored.text(ProviderField.BUCKET))
        assertEquals(listOf(ProviderField.SECRET_ACCESS_KEY), ProviderField.entries.filterNot(stored::isValid))
        assertFalse("secret" in completeForm.toString())
    }

    @Test
    fun `only numbers in the limits of the Core count`() {
        assertEquals(7, " 7 ".toNumberIn(KEEP_DAYS))
        assertEquals(0, "0".toNumberIn(KEEP_WEEKS))
        for (text in listOf("", "0", "367", "7.5", "-1", "99999999999")) assertNull(text.toNumberIn(KEEP_DAYS), text)
    }

    @Test
    fun `the page suggests every target that works, later the chosen ones`() = runBlocking {
        val cases = listOf(
            backupResponse(providerCheck = check("passed")) to (true to true),
            backupResponse(providerCheck = check("failed")) to (true to false),
            backupResponse(s3Enabled = true, providerCheck = check("failed")) to (false to true),
        )
        for ((response, expected) in cases) {
            answers[GET] = response
            val backup = checkNotNull(loadedControl().view.value.backup)
            assertEquals(expected, backup.suggestsDisk to backup.suggestsProvider)
        }
    }

    @Test
    fun `the state of a target also counts its trial restore`() = runBlocking {
        val success = "\"2026-12-01T00:00:00Z\""
        val states = mapOf(
            target() to BackupTargetState.NO_BACKUP_YET,
            target(success) to BackupTargetState.DONE,
            target(success, error = "\"disk_missing\"") to BackupTargetState.PROBLEM,
            target(success, trialError = "\"not_restorable\"") to BackupTargetState.PROBLEM,
        )
        for ((target, state) in states) {
            answers[GET] = backupResponse(disk = target)
            assertEquals(state, loadedControl().view.value.backup?.disk?.state)
        }

        // Only the targets that are on count for the whole.
        answers[GET] = backupResponse(s3Enabled = true, disk = target(success, error = "\"disk_missing\""))
        assertEquals(BackupTargetState.NO_BACKUP_YET, loadedControl().view.value.backup?.state)
        answers[GET] = backupResponse(diskEnabled = true, s3Enabled = true, disk = target(success, error = "\"disk_missing\""))
        assertEquals(BackupTargetState.PROBLEM, loadedControl().view.value.backup?.state)
    }

    @Test
    fun `the page loads again only while something is going on`() = runBlocking {
        val control = control()
        answers[GET] = backupResponse(isRunning = true)
        val watching = async { control.watch(reloadMilliseconds = 10) }
        awaitLoads(3)

        answers[GET] = backupResponse(providerCheck = check("pending"))
        awaitLoads(requests.size + 3)

        answers[GET] = backupResponse(providerCheck = check("passed"))
        control.view.first { it.backup?.canUseProvider == true }
        val count = requests.size
        delay(200)
        assertEquals(count, requests.size)

        // The next action starts it again, and leaving the page ends it.
        answers[GET] = backupResponse(isRunning = true)
        control.backUpNow()
        awaitLoads(count + 5)
        watching.cancelAndJoin()
        val finalCount = requests.size
        delay(200)
        assertEquals(finalCount, requests.size)
    }

    private suspend fun awaitLoads(count: Int) = withTimeout(10_000) { while (requests.size < count) delay(1) }

    @Test
    fun `a second tap during an action does nothing`() = runBlocking {
        val control = loadedControl()
        val first = async(start = CoroutineStart.UNDISPATCHED) { control.switchOff() } // runs until it waits for the Core
        assertFalse(control.switchOff())
        assertTrue(first.await())
        assertFalse(control.view.value.isBusy)
        assertEquals(1, requests.count { it.line == PUT_SETTINGS })
    }

    @Test
    fun `the address at Healthchecks is set and removed`() = runBlocking {
        val control = loadedControl()

        assertTrue(control.changeHealthchecks(" https://hc.example.org/ping/abc "))
        assertEquals("\"https://hc.example.org/ping/abc\"", sent(PUT_HEALTHCHECKS)?.get("url").toString())

        assertTrue(control.changeHealthchecks(null))
        assertEquals("null", sent(PUT_HEALTHCHECKS)?.get("url").toString())
    }

    @Test
    fun `an address at Healthchecks is a plain https address`() {
        assertTrue("https://hc.example.org/ping/abc_1-2".isHealthchecksAddress())
        assertTrue(" https://hc.example.org:8443 ".isHealthchecksAddress())
        for (address in listOf(
            "",
            "http://hc.example.org",
            "hc.example.org/ping",
            "https://user@hc.example.org",
            "https://hc.example.org/ping?a=1",
            "https://hc.example.org/ping#a",
            "https://hc.example.org/pi ng",
            "https://hc.example.org/ping\nx",
            "https://hc.example.org/" + "a".repeat(500),
        )) {
            assertFalse(address.isHealthchecksAddress(), address)
        }
    }

    private val completeForm = listOf(
        ProviderField.ENDPOINT to " s3.example.com/ ",
        ProviderField.REGION to "eu-central-1",
        ProviderField.BUCKET to "my-backup",
        ProviderField.ACCESS_KEY_ID to "key-1",
        ProviderField.SECRET_ACCESS_KEY to "secret\n",
    ).fold(ProviderForm(current = null)) { form, (field, text) -> form.with(field, text) }

    private companion object {
        const val GET = "GET /backup"
        const val PUT_SETTINGS = "PUT /backup/settings"
        const val PUT_PROVIDER = "PUT /backup/provider"
        const val PUT_HEALTHCHECKS = "PUT /backup/healthchecks"
        const val PUT_DISK = "PUT /backup/disk"
        const val RELOAD_DISKS = "POST /backup/disks/reload"
        const val CREATE = "POST /backup/password"
        const val CONFIRM = "POST /backup/password/confirm"
        const val CHECK = "POST /backup/provider/check"
        const val RUN = "POST /backup/run"
        const val PASSWORD_ID = "00000000-0000-4000-8000-000000000001"
        val newPassword get() = jsonResponse("""{"id":"$PASSWORD_ID","password":"correct-horse"}""")
    }
}
