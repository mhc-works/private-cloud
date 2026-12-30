package mhc.privatecloud.logic

import kotlin.math.pow
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Checks the tokens from `vertrag/design-tokens.json` for a property that holds for any values: text stays readable. */
class DesignTokensTest {
    private fun luminance(color: Long): Double {
        fun channel(shift: Int): Double {
            val c = ((color shr shift) and 0xFF) / 255.0
            return if (c <= 0.03928) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)
        }
        return 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    private fun contrast(first: Long, second: Long): Double {
        val (lighter, darker) = listOf(luminance(first), luminance(second)).sortedDescending()
        return (lighter + 0.05) / (darker + 0.05)
    }

    @Test
    fun `text has at least the contrast of WCAG AA`() {
        val pairs = mapOf(
            "light: text on background" to (DesignTokens.Light.ON_BACKGROUND to DesignTokens.Light.BACKGROUND),
            "light: text on primary" to (DesignTokens.Light.ON_PRIMARY to DesignTokens.Light.PRIMARY),
            "light: error on background" to (DesignTokens.Light.ERROR to DesignTokens.Light.BACKGROUND),
            "light: ok on background" to (DesignTokens.Light.OK to DesignTokens.Light.BACKGROUND),
            "dark: text on background" to (DesignTokens.Dark.ON_BACKGROUND to DesignTokens.Dark.BACKGROUND),
            "dark: text on primary" to (DesignTokens.Dark.ON_PRIMARY to DesignTokens.Dark.PRIMARY),
            "dark: error on background" to (DesignTokens.Dark.ERROR to DesignTokens.Dark.BACKGROUND),
            "dark: ok on background" to (DesignTokens.Dark.OK to DesignTokens.Dark.BACKGROUND),
        )
        for ((name, pair) in pairs) {
            assertTrue(contrast(pair.first, pair.second) >= 4.5, "contrast too low: $name")
        }
    }

    @Test
    fun `warning icons have at least the contrast of WCAG AA for graphics`() {
        assertTrue(contrast(DesignTokens.Light.WARNING, DesignTokens.Light.BACKGROUND) >= 3.0)
        assertTrue(contrast(DesignTokens.Dark.WARNING, DesignTokens.Dark.BACKGROUND) >= 3.0)
    }

    @Test
    fun `the fonts have names`() {
        assertEquals("sans-serif", DesignTokens.FONT_TEXT)
        assertTrue(DesignTokens.FONT_HEADING.isNotBlank())
    }
}
