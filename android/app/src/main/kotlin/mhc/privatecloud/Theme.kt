package mhc.privatecloud

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import mhc.privatecloud.logic.DesignTokens

/** Colors of the current theme that Material 3 does not have; read them through [PrivateCloudColors]. */
private val LocalOkColor = staticCompositionLocalOf { Color.Unspecified }
private val LocalWarningColor = staticCompositionLocalOf { Color.Unspecified }

object PrivateCloudColors {
    val ok: Color
        @Composable @ReadOnlyComposable
        get() = LocalOkColor.current

    /** Only for icons: too light for text. */
    val warning: Color
        @Composable @ReadOnlyComposable
        get() = LocalWarningColor.current
}

/** Compose theme from the design tokens of the contract (`vertrag/design-tokens.json`, ADR 0006); no color values here. */
@Composable
fun PrivateCloudTheme(isDark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    // Light and dark differ only in the tokens, so one mapping serves both.
    val base = if (isDark) darkColorScheme() else lightColorScheme()
    val colors = if (isDark) {
        with(DesignTokens.Dark) { base.with(PRIMARY, ON_PRIMARY, BACKGROUND, ON_BACKGROUND, ERROR) }
    } else {
        with(DesignTokens.Light) { base.with(PRIMARY, ON_PRIMARY, BACKGROUND, ON_BACKGROUND, ERROR) }
    }
    val ok = Color(if (isDark) DesignTokens.Dark.OK else DesignTokens.Light.OK)
    val warning = Color(if (isDark) DesignTokens.Dark.WARNING else DesignTokens.Light.WARNING)

    CompositionLocalProvider(LocalOkColor provides ok, LocalWarningColor provides warning) {
        MaterialTheme(colorScheme = colors, typography = tokenTypography(), content = content)
    }
}

private fun ColorScheme.with(
    primary: Long,
    onPrimary: Long,
    background: Long,
    onBackground: Long,
    error: Long,
) = copy(
    primary = Color(primary),
    onPrimary = Color(onPrimary),
    background = Color(background),
    onBackground = Color(onBackground),
    surface = Color(background),
    onSurface = Color(onBackground),
    onSurfaceVariant = Color(onBackground),
    // Navigation bar, dialogs and menus.
    surfaceContainer = Color(background),
    surfaceContainerHigh = Color(background),
    // The chosen part of a time.
    primaryContainer = Color(primary),
    onPrimaryContainer = Color(onPrimary),
    secondaryContainer = Color(primary),
    onSecondaryContainer = Color(onPrimary),
    error = Color(error),
)

/** All 15 styles: Display, Headline and Title use the heading font, Body and Label the text font. */
private fun tokenTypography(): Typography {
    val textFont = fontFamily(DesignTokens.FONT_TEXT)
    val headingFont = fontFamily(DesignTokens.FONT_HEADING)
    val headingWeight = FontWeight(DesignTokens.FONT_HEADING_WEIGHT)
    fun TextStyle.heading() = copy(fontFamily = headingFont, fontWeight = headingWeight)
    fun TextStyle.text() = copy(fontFamily = textFont)
    val default = Typography()
    return default.copy(
        displayLarge = default.displayLarge.heading(),
        displayMedium = default.displayMedium.heading(),
        displaySmall = default.displaySmall.heading(),
        headlineLarge = default.headlineLarge.heading(),
        headlineMedium = default.headlineMedium.heading(),
        headlineSmall = default.headlineSmall.heading(),
        titleLarge = default.titleLarge.heading(),
        titleMedium = default.titleMedium.heading(),
        titleSmall = default.titleSmall.heading(),
        bodyLarge = default.bodyLarge.text(),
        bodyMedium = default.bodyMedium.text(),
        bodySmall = default.bodySmall.text(),
        labelLarge = default.labelLarge.text(),
        labelMedium = default.labelMedium.text(),
        labelSmall = default.labelSmall.text(),
    )
}

/** The tokens name generic font families; any other name falls back to the sans-serif system font. */
private fun fontFamily(name: String): FontFamily = when (name) {
    "serif" -> FontFamily.Serif
    "monospace" -> FontFamily.Monospace
    else -> FontFamily.SansSerif
}
