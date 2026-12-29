package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabColors
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.theme.WithColors

/**
 * The colors of the whole cards that stand on glass, so that what is drawn on them needs to know nothing of it. What is chosen, as the
 * lanes to take, is on a darker ground.
 */
private fun onGlass(lcd: LcdColors, quiet: Color, chosen: Color) = CabColors(
    page = lcd.glass, card = lcd.glass, edge = lcd.rim, soft = lcd.ghost, ink = lcd.lit, inkQuiet = quiet, line = lcd.rim,
    accent = lcd.lit, onAccent = lcd.glass, accentSoft = chosen, onAccentSoft = lcd.lit, danger = lcd.red, dangerSoft = lcd.redGhost,
)

private val OnGlassDay = onGlass(LcdDay, quiet = Color(0xFF3F5148), chosen = Color(0xFFADBEB3))
private val OnGlassNight = onGlass(LcdNight, quiet = Color(0xFF35A896), chosen = Color(0xFF15444A))

/**
 * A card over the map: a [Panel] and, in the LCD layout, the glass of a display on it with colors of its own.
 * [content] is told how wide the [frame] around the glass is, 0 without one, to take it off its own margins: a card is as large in every layout.
 */
@Composable
internal fun CardFace(shape: RoundedCornerShape, modifier: Modifier = Modifier, frame: Dp = if (LocalSmallOverlay.current) 3.dp else 5.dp, elevation: Dp = OverlayElevation, content: @Composable (frame: Dp) -> Unit) {
    if (LocalOverlayLook.current != OverlayLook.LCD) return Panel(modifier, shape = shape, elevation = elevation) { content(0.dp) }
    val inner = RoundedCornerShape(with(LocalDensity.current) { shape.topStart.toPx(Size.Zero, this).toDp() } - frame)
    val colors = if (LocalDarkTheme.current) OnGlassNight else OnGlassDay
    Panel(modifier, shape = shape, elevation = elevation) {
        Box(Modifier.glass(frame, inner), propagateMinConstraints = true) {
            WithColors(colors) { CompositionLocalProvider(LocalInk provides colors.ink) { content(frame) } }
        }
    }
}

/** A figure on a [CardFace], on one line: its numbers are in segments on glass, as large as the words of [style] would be. */
@Composable
internal fun Figure(text: String, style: TextStyle, modifier: Modifier = Modifier, color: Color = LocalInk.current) {
    val look = LocalOverlayLook.current
    if (look != OverlayLook.LCD && look != OverlayLook.VFD) return Text(text, modifier, style = style, color = color, maxLines = 1, softWrap = false)
    val size = with(LocalDensity.current) { style.fontSize.toDp() }
    // On black glass the numbers are lit and the words between them are not.
    if (look == OverlayLook.VFD) return SegmentWords(text, size * 0.82f, if (color == LocalInk.current || color == Cab.colors.inkQuiet) Cab.colors.accent else color, Color.Transparent, modifier.padding(top = size * 0.14f), units = 0.85f, quiet = color)
    // The room words have over them, which the drawn digits would lack. A unit beside small numbers is nearly as large as they are, to be read.
    SegmentWords(text, size * 0.82f, color, Lcd.ghost, modifier.padding(top = size * 0.14f), units = if (style.fontSize.value < 20f) 0.92f else 0.7f)
}
