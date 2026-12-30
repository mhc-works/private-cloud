package mhc.privatecloud.logic

import kotlin.test.Test
import kotlin.test.assertEquals

class NavigationTest {
    private val trip = Page.OneChecklist("trip")
    private val start = Navigation()

    @Test
    fun `the App starts with Today`() {
        assertEquals(Page.Today, start.current)
        assertEquals(false, start.canGoBack)
        assertEquals(start, start.back())
    }

    @Test
    fun `back undoes one step, also across areas`() {
        val navigation = start.openArea(Area.CHECKLISTS).open(trip).openArea(Area.TODAY).open(trip)

        assertEquals(trip, navigation.current)
        assertEquals(Page.Today, navigation.back().current)
        assertEquals(trip, navigation.back().back().current)
        assertEquals(Page.AllChecklists, navigation.back().back().back().current)
        assertEquals(navigation, navigation.open(trip), "opening the current page is no step")
    }

    @Test
    fun `an area opens where the User left it, and the current one at its start`() {
        val left = start.openArea(Area.CHECKLISTS).open(trip).openArea(Area.TODAY)

        val returned = left.openArea(Area.CHECKLISTS)
        assertEquals(trip, returned.current)
        assertEquals(Page.AllChecklists, returned.openArea(Area.CHECKLISTS).current)
        assertEquals(Page.Today, start.open(Page.Account).openArea(Area.TODAY).current)
    }

    @Test
    fun `no way leads back to a deleted Checklist`() {
        val deleted = start.openArea(Area.CHECKLISTS).open(trip).openArea(Area.TODAY).open(trip).without(trip)

        assertEquals(listOf(Page.Today, Page.AllChecklists, Page.Today, Page.AllChecklists), deleted.history)
        assertEquals(listOf<Page>(Page.AllChecklists), Navigation(listOf(trip)).without(trip).history)
        assertEquals(
            listOf(Page.Today, Page.AllChecklists),
            start.openArea(Area.CHECKLISTS).open(trip).openArea(Area.CHECKLISTS).without(trip).history,
        )
    }

    @Test
    fun `the history survives a restart of the Activity`() {
        val navigation = start.open(Page.Account).open(Page.Backup).openArea(Area.CHECKLISTS).open(trip)

        assertEquals(navigation, Navigation.restore(navigation.save()))
        assertEquals(start, Navigation.restore(listOf("unknown")))
    }
}
