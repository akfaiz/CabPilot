package com.akfaiz.cabpilot.ui.theme

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.View
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.ui.components.LocalUnits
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

/** Every color the app's own components are drawn with. */
@Immutable
data class CabColors(
    /** Behind everything on a screen that is not the map. */
    val page: Color,
    /** Cards, floating buttons and the faces of the dials. */
    val card: Color,
    /** The line around a card: only seen where a shadow would not be. */
    val edge: Color,
    /** Fields, quiet buttons and tracks: a step away from the card they lie on. */
    val soft: Color,
    val ink: Color,
    val inkQuiet: Color,
    /** Between rows, and around what is not chosen. */
    val line: Color,
    /** The brand's teal: the main action, what is on, the needles. */
    val accent: Color,
    val onAccent: Color,
    val accentSoft: Color,
    val onAccentSoft: Color,
    val danger: Color,
    val dangerSoft: Color,
)

private val LightColors = CabColors(
    page = Brand.IceWhite,
    card = Color.White,
    edge = Color(0xFFE1ECF3),
    soft = Color(0xFFEAF2F8),
    ink = Brand.Ink,
    inkQuiet = Color(0xFF4F6573),
    line = Color(0xFFD3E2EC),
    accent = Brand.DarkTeal,
    onAccent = Color.White,
    accentSoft = Color(0xFFD6F4EF),
    onAccentSoft = Color(0xFF055F57),
    danger = Color(0xFFB42318),
    dangerSoft = Color(0xFFFCE9E7),
)

private val DarkColors = CabColors(
    page = Color(0xFF0D1C2A),
    card = Brand.CabNavy,
    edge = Color(0xFF234058),
    soft = Color(0xFF1B3A55),
    ink = Brand.IceWhite,
    inkQuiet = Color(0xFFA9BDCA),
    line = Color(0xFF264660),
    accent = Brand.NavigationTeal,
    onAccent = Brand.CabNavy,
    accentSoft = Color(0xFF14484C),
    onAccentSoft = Color(0xFF6FF0DC),
    danger = Color(0xFFFF9A8F),
    dangerSoft = Color(0xFF45272B),
)

/** Whether the app is drawn dark: its own choice, or the device's when the choice is System. */
val LocalDarkTheme = staticCompositionLocalOf { true }

private val LocalCabColors = staticCompositionLocalOf { DarkColors }

/** The app's look, read from any composable. */
object Cab {
    val colors: CabColors @Composable @ReadOnlyComposable get() = LocalCabColors.current
}

/** The corners of the app: one family, from the largest card to what lies inside it. */
object CabShapes {
    val card = RoundedCornerShape(18.dp)
    val button = RoundedCornerShape(14.dp)
    val inner = RoundedCornerShape(10.dp)
    val pill = CircleShape
}

/** Colors used for state, always paired with words or an icon so color is never the only signal. */
object StatusColors {
    val live: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Brand.NavigationTeal else Brand.DarkTeal
    val stale: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFFF2C46D) else Color(0xFF8A5A00)
    val offline: Color @Composable @ReadOnlyComposable get() = if (LocalDarkTheme.current) Color(0xFF9AA4AD) else Color(0xFF5B6B77)
    val problem: Color @Composable @ReadOnlyComposable get() = Cab.colors.danger
}

/**
 * The colors of what floats over the map. Light: neutral ink on white, so the cards do not compete with the route.
 * Dark: the brand's navy, as the rest of the app, so they belong to the navy map under them. Actions keep the app's
 * teal, so a button reads the same on the map as on every other screen. [black]: the plates beside black instruments, which
 * are the same in either theme.
 */
@Composable
fun MapOverlayTheme(black: Boolean, content: @Composable () -> Unit) {
    val colors = LocalDashboardColors.current ?: if (black) {
        InstrumentColors
    } else if (LocalDarkTheme.current) {
        DarkColors
    } else {
        LightColors.copy(
            edge = Color.Transparent,
            soft = Color(0xFFF1F1F1),
            ink = Color(0xFF1C1C1C),
            inkQuiet = Color(0xFF5E5E5E),
            line = Color(0xFFE4E4E4),
        )
    }
    CompositionLocalProvider(LocalDarkTheme provides (black || LocalDarkTheme.current)) { WithColors(colors, content) }
}

/** The plates beside the instruments of the classic layout: as black as their faces, with the app's teal for actions. */
private val InstrumentColors = DarkColors.copy(
    page = Color(0xFF0B0B0C),
    card = Color(0xFF1B1C1E),
    edge = Color(0xFF7C8084),
    soft = Color(0xFF2D2F32),
    ink = Color(0xFFF4F5F5),
    inkQuiet = Color(0xFFB4B7BA),
    line = Color(0xFF3F4246),
    onAccent = Color(0xFF0B1F1C),
    accentSoft = Color(0xFF17403C),
    danger = Color(0xFFFF6459),
    dangerSoft = Color(0xFF43201A),
)

/** The red of the modern dashboard, and of the lamps of both: the rings, lamps, figures and cards all warn in the same one. */
val DashboardRed = Color(0xFFFF5A50)

/** The modern dashboard's: white and one ice blue on black, as a screen behind the wheel. */
private val ModernColors = CabColors(
    page = Color(0xFF07090C),
    card = Color(0xFF13171C),
    edge = Color(0xFF2C343D),
    soft = Color(0xFF1D232A),
    ink = Color(0xFFF4F8FB),
    inkQuiet = Color(0xFF9DAAB6),
    line = Color(0xFF2C343D),
    accent = Color(0xFF7CC8FF),
    onAccent = Color(0xFF06121C),
    accentSoft = Color(0xFF17324A),
    onAccentSoft = Color(0xFFB5DFFF),
    danger = DashboardRed,
    dangerSoft = Color(0xFF3A1F26),
)

/** The retro dashboard's: black plates with a metal edge and white ink on dark leather, and amber for what is picked out. The panel is shaded over the page. */
private val RetroColors = CabColors(
    page = Color(0xFF26282B),
    card = Color(0xFF131416),
    edge = Color(0xFF7C8084),
    soft = Color(0xFF292B2E),
    ink = Color(0xFFF4F5F5),
    inkQuiet = Color(0xFFB4B7BA),
    line = Color(0xFF3D4044),
    accent = Color(0xFFFFB02E),
    onAccent = Color(0xFF241703),
    accentSoft = Color(0xFF43320F),
    onAccentSoft = Color(0xFFFFD999),
    danger = Color(0xFFFF6A5C),
    dangerSoft = Color(0xFF43201A),
)

/** Those of the road signs dashboard: white plates with black edges on pale concrete, and the blue of motorway signs for what is picked out. */
private val SignColors = CabColors(
    page = Color(0xFFD9DBD6),
    card = Color.White,
    edge = Color(0xFF15181A),
    soft = Color(0xFFE9EBE7),
    ink = Color(0xFF15181A),
    inkQuiet = Color(0xFF4C5357),
    line = Color(0xFFB9BDB9),
    accent = Color(0xFF0A4DA2),
    onAccent = Color.White,
    accentSoft = Color(0xFFD5E3F4),
    onAccentSoft = Color(0xFF083D82),
    danger = Color(0xFFC4161F),
    dangerSoft = Color(0xFFFBE2E1),
)

/** Those of the VFD dashboard: pale words on black glass, and the blue-green of its segments for what is lit. */
private val VfdColors = CabColors(
    page = Color(0xFF030606),
    card = Color(0xFF050A0A),
    edge = Color(0xFF38474A),
    soft = Color(0xFF0D1415),
    ink = Color(0xFFC3CCCE),
    inkQuiet = Color(0xFF93A3A5),
    line = Color(0xFF24393B),
    accent = Color(0xFF6FF5DC),
    onAccent = Color(0xFF04211D),
    accentSoft = Color(0xFF0F302D),
    onAccentSoft = Color(0xFFA8FBEA),
    danger = Color(0xFFFF6256),
    dangerSoft = Color(0xFF3A1512),
)

/** The way on that dashboard, the turn and its lanes: in amber, as the route on its map. */
internal val VfdWayColors = VfdColors.copy(
    soft = Color(0xFF050A0A),
    ink = Color(0xFFFF9F3A),
    inkQuiet = Color(0xFFC98A45),
    accent = Color(0xFFFF9F3A),
    onAccent = Color(0xFF241403),
    accentSoft = Color(0xFF1F1509),
    onAccentSoft = Color(0xFFFFC98A),
)

/** Those of the cockpit dashboard: white on black, and the cyan of what the pilot sets for what is on. */
private val CockpitColors = CabColors(
    page = Color(0xFF06080A),
    card = Color(0xFF07090B),
    edge = Color(0xFF3A444E),
    soft = Color(0xFF11161B),
    ink = Color(0xFFF2F5F7),
    inkQuiet = Color(0xFF8D99A5),
    line = Color(0xFF3A444E),
    accent = Color(0xFF4BD3FF),
    onAccent = Color(0xFF03222E),
    accentSoft = Color(0xFF0E2A35),
    onAccentSoft = Color(0xFFA6E8FF),
    danger = Color(0xFFFF5B4F),
    dangerSoft = Color(0xFF3A1512),
)

/** The way on that dashboard, the arrival and the turn: magenta, as the route on its map. */
internal val CockpitWayColors = CockpitColors.copy(
    soft = Color(0xFF07090B),
    accent = Color(0xFFFF62D8),
    onAccent = Color(0xFF2B0422),
    accentSoft = Color(0xFF1F0E1A),
    onAccentSoft = Color(0xFFFFB3EB),
)

/** Its lanes, with the arrows in that color too. */
internal val CockpitLaneColors = CockpitWayColors.copy(ink = Color(0xFFFF62D8))

/** What is written on a blue sign: white, and the lanes on a darker blue. */
internal val BlueSignColors = CabColors(
    page = Color(0xFF0A4DA2),
    card = Color(0xFF0A4DA2),
    edge = Color.White,
    soft = Color(0xFF083D82),
    ink = Color.White,
    inkQuiet = Color(0xFFD3E2F5),
    line = Color(0xFF3D73BB),
    accent = Color.White,
    onAccent = Color(0xFF0A4DA2),
    accentSoft = Color(0xFF083D82),
    onAccentSoft = Color.White,
    danger = Color(0xFFFFB3AA),
    dangerSoft = Color(0xFF083D82),
)

/** The dashboard's colors while it is shown; what floats on the map then takes them too. */
private val LocalDashboardColors = staticCompositionLocalOf<CabColors?> { null }

/**
 * The colors of the dashboard of the given [style], which are its own whatever the theme: it is a truck's instrument
 * panel, not a page. With no style the theme around stays. Both are drawn by the same calls, so turning it on or off
 * keeps what is inside, which reads its figures' [units] here too. It takes the system's bars along, but for a picture of
 * the dashboard on another page, which leaves them as they are ([wholeWindow] false).
 */
@Composable
fun DashboardTheme(style: DashboardStyle?, units: UnitSystem, wholeWindow: Boolean = true, content: @Composable () -> Unit) {
    val appDark = LocalDarkTheme.current
    val colors = when (style) {
        null -> Cab.colors
        DashboardStyle.MODERN -> ModernColors
        DashboardStyle.RETRO -> RetroColors
        DashboardStyle.SIGNS -> SignColors
        DashboardStyle.VFD -> VfdColors
        DashboardStyle.COCKPIT -> CockpitColors
    }
    // What says a state, and the map's own style, are those of a dark surface or a light one, as the panel is.
    val dark = when (style) {
        null -> appDark
        DashboardStyle.MODERN, DashboardStyle.RETRO, DashboardStyle.VFD, DashboardStyle.COCKPIT -> true
        DashboardStyle.SIGNS -> false
    }
    val view = LocalView.current
    if (style != null && wholeWindow && !view.isInEditMode) {
        // The icons are to be read on the panel. Said again with each composition: the app's theme says otherwise whenever
        // it is composed.
        SideEffect { view.darkBars(!dark) }
        DisposableEffect(view) { onDispose { view.darkBars(!appDark) } }
    }
    CompositionLocalProvider(LocalDarkTheme provides dark, LocalDashboardColors provides colors.takeIf { style != null }, LocalUnits provides units) {
        WithColors(colors, content)
    }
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
        WithColors(if (dark) DarkColors else LightColors, content)
    }
}

/** Hands [colors] to everything inside, with the press shade and the text cursor that go with them. */
@Composable
internal fun WithColors(colors: CabColors, content: @Composable () -> Unit) {
    val press = remember(colors) { PressShade(colors.ink) }
    val selection = remember(colors) { TextSelectionColors(handleColor = colors.accent, backgroundColor = colors.accent.copy(alpha = 0.3f)) }
    CompositionLocalProvider(
        LocalCabColors provides colors,
        LocalIndication provides press,
        LocalTextSelectionColors provides selection,
        content = content,
    )
}

/** Whether the icons of the system's bars are drawn dark, for a light page under them. */
private fun View.darkBars(dark: Boolean) {
    val window = context.findActivity()?.window ?: return
    val controller = WindowCompat.getInsetsController(window, this)
    controller.isAppearanceLightStatusBars = dark
    controller.isAppearanceLightNavigationBars = dark
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
