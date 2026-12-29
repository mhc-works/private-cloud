package mhc.privatecloud.logic

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class CoreAddressTest {
    private fun problem(input: String) = (CoreAddress.check(input) as? AddressCheck.Invalid)?.problem

    @Test
    fun `a host name becomes an https address`() {
        assertEquals("https://core.example.org", address("core.example.org").baseUrl)
    }

    @Test
    fun `https prefix, port, upper case and a slash at the end are accepted`() {
        val address = address("  https://Core.example.org:8443/  ")
        assertEquals("https://core.example.org:8443", address.baseUrl)
        assertEquals("core.example.org:8443", address.text)
    }

    @Test
    fun `an empty input is a problem of its own`() {
        assertEquals(AddressProblem.EMPTY, problem("   "))
    }

    @Test
    fun `unencrypted http is rejected`() {
        assertEquals(AddressProblem.NOT_ENCRYPTED, problem("http://core.example.org"))
    }

    @Test
    fun `paths, credentials and spaces are rejected`() {
        for (input in listOf(
            "core.example.org/api",
            "user@core.example.org",
            "core example.org",
            "core.example.org?x=1",
            "https://",
            ":443",
        )) {
            assertEquals(AddressProblem.NOT_A_HOST, problem(input), input)
        }
    }

    @Test
    fun `a missing or invalid stored value is no address`() {
        assertNull(CoreAddress.parse(null))
        assertNull(CoreAddress.parse(""))
        assertNull(CoreAddress.parse("broken/path"))
    }
}
