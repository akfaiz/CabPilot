package com.akfaiz.cabpilot.ui.theme

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import com.akfaiz.cabpilot.core.domain.ThemeMode

/** The brand kit's colors (cabpilot-brand-assets/brand/palette.json). */
object Brand {
    val CabNavy = Color(0xFF112536)
    val NavigationTeal = Color(0xFF32DDC3)
    val IceWhite = Color(0xFFF5FBFF)
    val Ink = Color(0xFF142D3C)
    val MutedSlate = Color(0xFF637887)

    /** The teal that is readable as words on a light page. */
    val DarkTeal = Color(0xFF087D73)
}

private val LightScheme = lightColorScheme(
    primary = Brand.DarkTeal,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD6F4EF),
    onPrimaryContainer = Color(0xFF055F57),
    secondary = Color(0xFF4F6573),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFD6F4EF),
    onSecondaryContainer = Color(0xFF055F57),
    tertiary = Color(0xFF087D73),
    surfaceTint = Brand.DarkTeal,
    surfaceContainer = Color(0xFFEAF4FA),
    surfaceContainerHigh = Color(0xFFE3EEF5),
    background = Brand.IceWhite,
    onBackground = Brand.Ink,
    surface = Color.White,
    onSurface = Brand.Ink,
    surfaceVariant = Color(0xFFE3EEF5),
    onSurfaceVariant = Color(0xFF4F6573),
    outline = Color(0xFF6A8191),
    outlineVariant = Color(0xFFD3E2EC),
    error = Color(0xFFB42318),
    onError = Color.White,
)

private val DarkScheme = darkColorScheme(
    primary = Brand.NavigationTeal,
    onPrimary = Brand.CabNavy,
    primaryContainer = Color(0xFF14484C),
    onPrimaryContainer = Color(0xFF6FF0DC),
    secondary = Color(0xFFA9BDCA),
    onSecondary = Brand.CabNavy,
    secondaryContainer = Color(0xFF14484C),
    onSecondaryContainer = Color(0xFF6FF0DC),
    tertiary = Brand.NavigationTeal,
    surfaceTint = Brand.NavigationTeal,
    surfaceContainer = Color(0xFF15304A),
    surfaceContainerHigh = Color(0xFF1B3A55),
    background = Color(0xFF0D1C2A),
    onBackground = Brand.IceWhite,
    surface = Brand.CabNavy,
    onSurface = Brand.IceWhite,
    surfaceVariant = Color(0xFF15304A),
    onSurfaceVariant = Color(0xFFA9BDCA),
    outline = Color(0xFF6B8799),
    outlineVariant = Color(0xFF264660),
    error = Color(0xFFFF9A8F),
    onError = Color(0xFF561E18),
)

/** Whether the app is drawn dark: its own choice, or the device's when the choice is System. */
val LocalDarkTheme = staticCompositionLocalOf { true }

/** Colors used for state, always paired with words or an icon so color is never the only signal. */
object StatusColors {
    val live: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Brand.NavigationTeal else Brand.DarkTeal
    val stale: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFFF2C46D) else Color(0xFF8A5A00)
    val offline: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFF9AA4AD) else Color(0xFF5B6B77)
    val problem: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFFFF9A8F) else Color(0xFFB42318)
}

/**
 * The colors of what floats over the map: neutral ink on white (or the reverse), so the controls read the same
 * over any part of the map and do not compete with the route. The map keeps its own colors.
 */
@Composable
fun MapOverlayTheme(content: @Composable () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val dark = LocalDarkTheme.current
    val ink = if (dark) Color(0xFFF4F4F4) else Color(0xFF1C1C1C)
    val paper = if (dark) Color(0xFF1C1C1E) else Color.White
    MaterialTheme(
        colorScheme = scheme.copy(
            primary = ink,
            onPrimary = paper,
            surface = paper,
            onSurface = ink,
            surfaceVariant = if (dark) Color(0xFF2A2A2D) else Color(0xFFF1F1F1),
            onSurfaceVariant = if (dark) Color(0xFFA6A6AA) else Color(0xFF6E6E6E),
            outlineVariant = if (dark) Color(0xFF3A3A3E) else Color(0xFFE4E4E4),
        ),
        typography = MaterialTheme.typography,
        content = content,
    )
}

@Composable
fun CabPilotTheme(mode: ThemeMode, content: @Composable () -> Unit) {
    val dark = when (mode) {
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
        ThemeMode.LIGHT -> false
        ThemeMode.DARK -> true
    }
    // The status and navigation bars are transparent (edge to edge); their icons must read on the app's own
    // background, which is not always the device's.
    val view = LocalView.current
    if (!view.isInEditMode) {
        SideEffect {
            val window = view.context.findActivity()?.window ?: return@SideEffect
            val controller = WindowCompat.getInsetsController(window, view)
            controller.isAppearanceLightStatusBars = !dark
            controller.isAppearanceLightNavigationBars = !dark
        }
    }
    CompositionLocalProvider(LocalDarkTheme provides dark) {
        MaterialTheme(colorScheme = if (dark) DarkScheme else LightScheme, typography = CabPilotTypography, content = content)
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
