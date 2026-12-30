package mhc.privatecloud.logic

/** An area in the navigation bar. The start of an area is its first page. */
enum class Area { TODAY, CHECKLISTS }

/** A page of the App. */
sealed interface Page {
    val area: Area

    data object Today : Page {
        override val area = Area.TODAY
    }

    /** The User, the devices, the Session and the state of the Core. */
    data object Account : Page {
        override val area = Area.TODAY
    }

    /** Only for the Admin. */
    data object Backup : Page {
        override val area = Area.TODAY
    }

    data object AllChecklists : Page {
        override val area = Area.CHECKLISTS
    }

    data class OneChecklist(val id: String) : Page {
        override val area = Area.CHECKLISTS
    }
}

/** Where the User is and was (docs/design.md, Navigation). It is never empty. */
data class Navigation(val history: List<Page> = listOf(Page.Today)) {
    val current: Page get() = history.last()
    val canGoBack: Boolean get() = history.size > 1

    fun open(page: Page) = if (page == current) this else Navigation(history + page)

    /** Another area opens where the User left it, the current one at its start. */
    fun openArea(area: Area) = open(history.lastOrNull { it.area == area && area != current.area } ?: startOf(area))

    /** Undoes one step, also across areas. */
    fun back() = if (canGoBack) Navigation(history.dropLast(1)) else this

    /** After the Item of the page was deleted: the User stays in the area, and the way back never leads to the page. */
    fun without(page: Page): Navigation {
        val remaining = history.filter { it != page }.ifEmpty { listOf(startOf(page.area)) }
        val navigation = Navigation(remaining.filterIndexed { index, it -> index == 0 || it != remaining[index - 1] })
        return if (navigation.current.area == page.area) navigation else navigation.open(startOf(page.area))
    }

    /** The texts from which [restore] makes the same history. */
    fun save(): List<String> = history.map {
        when (it) {
            is Page.OneChecklist -> CHECKLIST_PREFIX + it.id
            else -> it.toString()
        }
    }

    companion object {
        private const val CHECKLIST_PREFIX = "checklist:"
        private val PAGES_WITHOUT_ID = listOf(Page.Today, Page.Account, Page.Backup, Page.AllChecklists)

        private fun startOf(area: Area) = when (area) {
            Area.TODAY -> Page.Today
            Area.CHECKLISTS -> Page.AllChecklists
        }

        fun restore(saved: List<String>): Navigation {
            val pages = saved.mapNotNull { text ->
                if (text.startsWith(CHECKLIST_PREFIX)) {
                    Page.OneChecklist(text.removePrefix(CHECKLIST_PREFIX))
                } else {
                    PAGES_WITHOUT_ID.find { it.toString() == text }
                }
            }
            return if (pages.isEmpty()) Navigation() else Navigation(pages)
        }
    }
}
