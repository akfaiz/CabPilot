package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.border
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes

/**
 * What the cards and buttons over the map are made of, to match the readings they stand beside: [PLAIN]; [ROUND], with round
 * buttons, each picture of a small card on a disc and its label over the figure, beside the rings of the digital layout; [PANEL],
 * with the label too, beside the panel; [LCD], in segments on glass, beside the display; [CLASSIC], black in chrome with round
 * buttons, beside the instruments; [RETRO], the black plates with a metal edge of that dashboard; [SIGN], flat white plates with a black
 * edge, as road signs, with the way on blue ones ([BlueSign]); [VFD], black glass in a thin line with its numbers in segments; or [COCKPIT], black in
 * a thin line too, with the way in magenta.
 *
 * Small cards that are [joined] stand together on one, with a line between two figures. Those of [metal] have an edge of it.
 */
enum class OverlayLook(val joined: Boolean = false, val metal: Boolean = false) {
    PLAIN, ROUND, PANEL(joined = true), LCD(joined = true), CLASSIC(metal = true), RETRO(metal = true), SIGN, VFD, COCKPIT
}

/** [OverlayLook.PLAIN] on every screen that is not the map's. */
val LocalOverlayLook = staticCompositionLocalOf { OverlayLook.PLAIN }

/** The look that goes with the map's [layout] or, while the screen is a dashboard, with its [style]. */
fun overlayLook(layout: MapLayout, style: DashboardStyle? = null): OverlayLook = when (style) {
    DashboardStyle.MODERN -> OverlayLook.PLAIN
    DashboardStyle.RETRO -> OverlayLook.RETRO
    DashboardStyle.SIGNS -> OverlayLook.SIGN
    DashboardStyle.VFD -> OverlayLook.VFD
    DashboardStyle.COCKPIT -> OverlayLook.COCKPIT
    null -> when (layout) {
        MapLayout.DIGITAL -> OverlayLook.ROUND
        MapLayout.PANEL -> OverlayLook.PANEL
        MapLayout.LCD -> OverlayLook.LCD
        MapLayout.MINIMALIST -> OverlayLook.PLAIN
        MapLayout.CLASSIC -> OverlayLook.CLASSIC
    }
}

/** As wide as that of the retro dashboard's bar of lamps. */
internal val MetalEdge = 2.dp

/** The black edge of a white plate. */
private val PlateEdge = 2.5.dp

/** The line around what lies on black glass, and in the cockpit. */
private val GlassEdge = 1.5.dp

/** The [face] of a card in the look around it: with a thin line, in those of metal an edge of chrome, or that of a sign. On black glass and in the cockpit its corners are those of a display. */
@Composable
internal fun Modifier.cardFace(shape: Shape, color: Color, elevation: Dp): Modifier {
    val look = LocalOverlayLook.current
    return when {
        look.metal -> face(shape, color, elevation = elevation).border(MetalEdge, Chrome, shape)
        // A sign is flat: its edge tells it from the map.
        look == OverlayLook.SIGN -> face(shape, color).border(PlateEdge, Cab.colors.edge, shape)
        look == OverlayLook.VFD -> face(VfdShape, color).border(GlassEdge, Cab.colors.edge, VfdShape)
        look == OverlayLook.COCKPIT -> face(CockpitShape, color).border(GlassEdge, Cab.colors.edge, CockpitShape)
        else -> face(shape, color, Cab.colors.edge, elevation)
    }
}

/** The colors of a button over the map: its [ground] and what stands on it. */
internal class ButtonInks(val ground: Color, val ink: Color)

/** Those of the look around it, [on] or not. On the glass it is the display turned over, on an instrument or black glass a lit picture. */
@Composable
internal fun buttonInks(on: Boolean): ButtonInks = when (LocalOverlayLook.current) {
    OverlayLook.LCD -> if (on) ButtonInks(Lcd.lit, Lcd.glass) else ButtonInks(Lcd.glass, Lcd.lit)
    OverlayLook.CLASSIC -> ButtonInks(DialBlack, if (on) CruiseGreen else DialInk)
    OverlayLook.VFD, OverlayLook.COCKPIT -> ButtonInks(Cab.colors.soft, if (on) Cab.colors.accent else Cab.colors.ink)
    else -> if (on) ButtonInks(Cab.colors.accent, Cab.colors.onAccent) else ButtonInks(Cab.colors.card, Cab.colors.ink)
}

private val ButtonFrame = 4.dp
private val SmallButtonFrame = 3.dp

/** The chrome around a round button is this share of its width on both sides together: as wide as that of the dials looks beside them. */
private const val BUTTON_RIM = 0.12f

/** The face of a button in the look around it, on its [ground]. All of it is drawn and nothing takes room, so the picture and the touch area stay as they are. */
@Composable
internal fun Modifier.buttonFace(small: Boolean, ground: Color, elevation: Dp): Modifier {
    val shape = if (small) CabShapes.inner else CabShapes.button
    return when (LocalOverlayLook.current) {
        OverlayLook.ROUND -> face(CabShapes.pill, ground, Cab.colors.edge, elevation)
        OverlayLook.LCD -> {
            val frame = if (small) SmallButtonFrame else ButtonFrame
            val rim = Lcd.rim
            face(shape, Cab.colors.card, Cab.colors.edge, elevation).drawBehind {
                val corner = CornerRadius(shape.topStart.toPx(size, this) - frame.toPx())
                val line = 1.dp.toPx()
                inset(frame.toPx()) { drawRoundRect(ground, cornerRadius = corner) }
                inset(frame.toPx() + line / 2) { drawRoundRect(rim, cornerRadius = corner, style = Stroke(line)) }
            }
        }
        OverlayLook.CLASSIC -> face(CabShapes.pill, ground, elevation = elevation).drawBehind { chromeRim(BUTTON_RIM) }
        else -> cardFace(shape, ground, elevation)
    }
}

/** The red of what points north: the display's own, that of the needles beside black instruments, or the one of a compass. */
internal val NorthRed: Color
    @Composable get() = when (LocalOverlayLook.current) {
        OverlayLook.LCD -> Lcd.red
        OverlayLook.CLASSIC, OverlayLook.RETRO -> NeedleRed
        OverlayLook.SIGN -> SignRed
        OverlayLook.VFD -> VfdRed
        OverlayLook.COCKPIT -> CockpitRed
        else -> Color(0xFFD64541)
    }
