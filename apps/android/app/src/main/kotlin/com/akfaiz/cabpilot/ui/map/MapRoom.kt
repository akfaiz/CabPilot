package com.akfaiz.cabpilot.ui.map

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.LonLat
import com.akfaiz.cabpilot.ui.components.HudMaxFontScale
import com.akfaiz.cabpilot.ui.components.OverlayButtonSize
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonBleed
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonSize
import kotlin.math.roundToInt

/** Where what floats over the map has come to stand, on the screen, in pixels: told by the layout, for the map to keep clear of. */
@Stable
internal class HudPlaces {
    /** Where the dashboard has its map, and how much of it the cards along its top and bottom cover. */
    var dashboardBottom by mutableIntStateOf(0)
    var mapSlot by mutableStateOf<Rect?>(null)
    var mapCover by mutableStateOf(MapCover())

    /** Where the dials and the arrival are: how far up the map they reach, and how much of its middle they leave. */
    var gaugesTop by mutableIntStateOf(Int.MAX_VALUE)
    var gaugesRight by mutableIntStateOf(0)
    var cardsTop by mutableIntStateOf(Int.MAX_VALUE)
    var cardsLeft by mutableIntStateOf(Int.MAX_VALUE)
    var cardsRight by mutableIntStateOf(0)

    /** Where the arrival is on the map: its details grow out of it. */
    var arrival by mutableStateOf<IntRect?>(null)

    /** The card of the job; null where the job is only a figure among others. */
    var job by mutableStateOf<IntRect?>(null)

    /** Where the middle is not free, the cards along the top may reach over the truck too: how far down they go. */
    var topCards by mutableIntStateOf(0)
}

/**
 * How the screen is shared between the map, what floats over it and the open panel, from the size of the [screen], what is
 * open at its [side] and the [places] things have taken. Numbers only: nothing here draws.
 */
internal class MapRoom(
    val density: Density,
    val screen: IntSize,
    val dashboard: Boolean,
    /** The minimalist layout: everything that floats is [small] on any screen, and further from the edges of a wide one. */
    val minimal: Boolean,
    side: SidePanel?,
    private val places: HudPlaces,
) {
    private val width = with(density) { screen.width.toDp() }
    val height = with(density) { screen.height.toDp() }
    private val wideScreen = width >= WideWidth

    /** What floats is drawn small: in the minimalist layout, and on a narrow screen, as a phone held upright, whatever it shows. */
    val small = minimal || !wideScreen

    /** The panel stands beside the map only where the dials and the arrival still fit next to it. */
    val panelBeside = width >= PanelBesideWidth

    /**
     * On the dashboard it stands beside the map wherever that is between the gauges. Where it lies over the map it gives way to
     * what is picked in it.
     */
    val panelStays = if (dashboard) screen.width > screen.height else panelBeside

    /** On an upright screen the buttons stand under everything else, by the thumbs, and the rest gives them the height. */
    val upright = screen.height >= screen.width
    val buttonsBelow = side == SidePanel.BUTTONS && upright
    val sideOpen = side == SidePanel.SEARCH || (side == SidePanel.BUTTONS && !upright)

    /** On a screen too narrow for both, the buttons lie over the right half of the map, and the truck keeps the left. */
    val buttonsOver = side == SidePanel.BUTTONS && sideOpen && !panelBeside && !dashboard
    val buttonsOverWidth = minOf(NavigationPanelWidth, width / 2)

    /**
     * How tall the buttons under an upright screen get. On a low one the last row shows by half, so that it is seen to scroll, and
     * what is over the panel keeps room.
     */
    val buttonsMost = minOf(height * BUTTONS_BELOW, maxOf(height - RoomOverButtons, ButtonsLeast))

    /** What the panel standing beside the map leaves clear: the buttons, the dials and the arrival keep out of its way. */
    val besidePanel = sideOpen && panelBeside && !dashboard
    val clear = if (besidePanel) NavigationPanelWidth + 12.dp else 0.dp

    /** While the panel stands over the right of the map, a place is flown to in the part still showing. */
    val panelInset = when {
        buttonsOver -> px(buttonsOverWidth + 12.dp)
        besidePanel -> px(NavigationPanelWidth + 12.dp)
        else -> 0
    }

    val buttonSize = if (small) SmallOverlayButtonSize else OverlayButtonSize
    val buttonGap = if (small) 0.dp else ButtonGap

    /** Three buttons in a column, as down the side. What stands at the top of a narrow screen is no wider than that either. */
    val buttonRun = buttonSize * 3 + buttonGap * 2

    /** A small button's face is set in from its touch area: it is moved out by as much, to line up with the cards. */
    val bleed = if (small) SmallOverlayButtonBleed else 0.dp
    val margin = if (minimal && wideScreen) MinimalEdgeMargin else EdgeMargin

    /** What a place looked at is kept clear of: the dials and the arrival, whole. */
    private val hudTop = minOf(places.gaugesTop, places.cardsTop)
    private val hudInset = if (hudTop == Int.MAX_VALUE) 0 else screen.height - hudTop + px(EdgeMargin)

    private val truckHalf = px(40.dp)
    private val middle = (screen.width - panelInset) / 2
    private val rightOfMiddleIsFree = wideScreen && places.cardsLeft - truckHalf > middle

    /** The truck drives down the middle of the map: where nothing stands there, it may sit as low as the dials. */
    private val middleIsFree = rightOfMiddleIsFree && places.gaugesRight + truckHalf < middle

    /** How much of the map is covered under and over the truck. */
    val truckBottomInset = if (dashboard) places.mapCover.bottom else if (middleIsFree) 0 else hudInset
    val truckTopInset = if (dashboard) places.mapCover.top else if (middleIsFree) 0 else places.topCards

    /** On a narrow screen the popup leaves the buttons down the side their column too, where it is still wide enough without it. */
    val popupClear = (EdgeMargin + buttonSize - bleed).let { column -> if (!wideScreen && width - column >= PopupLeastWidth) column else 0.dp }

    /** Where the dashboard has its map; null while the map has the whole screen. */
    val slot = places.mapSlot.takeIf { dashboard }

    /**
     * Where the camera puts a place looked [at]. It stands above the dials and the arrival. Where that leaves too little for the
     * popup over it, and nothing stands in the middle, it comes down between them. Elsewhere it comes down as far as what stands
     * under it allows, for the popup to stand under the turn and not over it. The popup has a row more with a [stepper].
     */
    fun focus(tick: Int, at: LonLat, stepper: Boolean): MapFocus {
        val lowest = minOf(if (rightOfMiddleIsFree) places.gaugesTop else hudTop, screen.height) - px(PinRoom)
        fun underTurn(needed: Int) = minOf(places.topCards + needed, lowest).coerceAtLeast(0)
        return when {
            // On the dashboard between the turn and the card that tells of the place.
            dashboard -> MapFocus(tick, at.lon, at.lat, bottomInsetPx = places.mapCover.bottom, highestPx = places.mapCover.top + px(DashboardPinRoom))
            // Told of in the panel's column, it has no popup over it: it only stands clear of the turn.
            besidePanel -> MapFocus(tick, at.lon, at.lat, panelInset, hudInset, underTurn(px(DashboardPinRoom)))
            else -> {
                val popup = px(PopupTopRoom + (if (stepper) PopupStepperRow else 0.dp) + PopupTextRoom * density.fontScale)
                MapFocus(tick, at.lon, at.lat, panelInset, hudInset, if (middleIsFree) popup else underTurn(popup))
            }
        }
    }

    /** Where the details of a card open: over the cards on the map; on the dashboard over its map, so the gauges stay in sight. */
    fun detailRight(): Int = slot?.let { it.center.x.roundToInt() + px(DetailCardWidth) / 2 } ?: places.cardsRight

    fun detailBottom(): Int = when {
        slot == null -> places.cardsTop
        screen.width > screen.height -> places.dashboardBottom + px(DetailCardGap)
        else -> slot.bottom.roundToInt() + px(DetailCardGap)
    }

    /** The card on the map that the details of the trip cover; null on the dashboard, where they open as the others do. */
    fun arrival(): IntRect? = places.arrival.takeIf { slot == null }

    /** The same of the card that the details of the job cover. */
    fun jobCard(): IntRect? = places.job.takeIf { slot == null }

    private fun px(length: Dp): Int = with(density) { length.roundToPx() }
}

/** What fits in the [width] and [height] between the edges, at this text size. */
internal class HudFit(width: Dp, height: Dp, room: MapRoom) {
    private val textScale = minOf(room.density.fontScale, HudMaxFontScale)
    val wide = width >= WideWidth

    /**
     * Beside the buttons the card gets what is left of the row. Where that is too little for a distance in full at this text size
     * (a narrow phone, or large text), the buttons take a row of their own above it.
     */
    val stackTop = !wide && width - room.buttonRun - EdgeMargin < (if (room.small) 72.dp + 80.dp * textScale else 78.dp + 100.dp * textScale)

    /** Not tall enough, at this text size, for the job's card among other cards. */
    val low = height < LowHeight * textScale

    /** Little height, a phone on its side or a small one upright: the cards at the bottom say less. */
    val short = height < if (wide) ShortHeight else ShortNarrowHeight + ShortNarrowText * textScale

    /**
     * Where the buttons have that row and the screen is low as well, no height is left for the map's own buttons under the turn: they
     * would lie over what is said there. They stand at the other end of the row, if it is long enough for both.
     */
    val sideOnTop = stackTop && short && width >= room.buttonRun * 2

    /** The buttons under a small upright screen leave no room for the arrival and the other buttons: closing the panel brings them back. */
    val crowded = room.buttonsBelow && height < CrowdedHeight * textScale

    /** Too little height, at this text size, for the offers of a stop under the turn: they stand beside it. */
    val offersBeside = height < ShortHeight * textScale

    /** On a small phone with large text the buttons under the turn card would reach its words. */
    val tightTurn = short && !wide && textScale > 1.1f

    /** There they do reach the side of the card, so the next traffic light stands under it and not in it. */
    val lightApart = tightTurn && !crowded

    /** The dashboard's text is large; its map between the gauges is then too low for buttons under the turn: they stand with the others. */
    private val largeText = room.density.fontScale > 1.15f
    val lowMap = wide && (short || largeText)

    /** The dashboard's gauges and map get what the cards leave: they are drawn small on an upright or a short screen. */
    val compact = short || !wide || largeText
}

/** From this width the cards have the corners of the screen to themselves; below it they share the width. */
private val WideWidth = 600.dp

/** From this width the Navigate panel stands beside the map; below it, over it. */
private val PanelBesideWidth = 840.dp

/** With less height than this between the edges, a wide screen is a phone on its side. */
internal val ShortHeight = 360.dp
private val LowHeight = 440.dp

/** A narrow screen is short with less height than what floats on it takes: this, and this much at the normal text size. */
private val ShortNarrowHeight = 450.dp
private val ShortNarrowText = 210.dp

/** What the popup over a pin takes, with the pin's gap and the status bar: its buttons and edges, and its lines of text. */
private val PopupTopRoom = 146.dp
private val PopupTextRoom = 66.dp

/** What stepping between places takes in the popup, where it has a row of its own. */
private val PopupStepperRow = 60.dp

/** What a pin needs under it to stand clear of the readings. */
private val PinRoom = 24.dp

/** What a pin takes over its place, to stand clear of the turn where it has no popup. */
private val DashboardPinRoom = 44.dp

/** With less width than this, edges included, the popup's buttons no longer fit in a row. */
private val PopupLeastWidth = 336.dp

/** Between everything that floats and the edge of the screen. */
internal val EdgeMargin = 12.dp
private val MinimalEdgeMargin = 20.dp

/** The buttons under an upright screen take no more than this share of its height, and leave this room over them, but always have two rows. */
private const val BUTTONS_BELOW = 0.42f
private val RoomOverButtons = 470.dp
private val ButtonsLeast = 230.dp

/** With less height than this over the buttons, only the next turn and the readings are there, at the usual text size. */
private val CrowdedHeight = 440.dp

/** Between two buttons side by side, and between two rows of them on a short screen. */
internal val ButtonGap = 8.dp
internal val ShortGap = 4.dp
