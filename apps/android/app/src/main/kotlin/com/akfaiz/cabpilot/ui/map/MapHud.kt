package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.connection.LiveState
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameEvent
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.LinkState
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.MapLayout
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Vehicle
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.MapNotice
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.CARD_SHARE
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.TruckCard

/** What there is to show of the drive, of one moment. */
internal class Drive(
    val live: LiveState,
    /** Where the truck is on this map; null while it may not be drawn there. */
    val marker: LiveMarker?,
    val notice: MapNotice,
    val route: RouteOnMap?,
    /** How the PC fared with the route, when the game does run this map: one that cannot be drawn says why. */
    val routeStatus: RouteStatus?,
    val turn: Guidance?,
    val readings: Readings,
    /** What has just happened, said for a while. */
    val news: List<GameEvent>,
    val status: String,
    /** The traffic lights are shown: how far the next one on the route is, too. */
    showTrafficLights: Boolean,
) {
    val fresh: Boolean = live.isFresh
    val snapshot: TelemetrySnapshot? = live.snapshot
    val vehicle: Vehicle? = snapshot?.vehicle
    val game: GameKind = snapshot?.game ?: GameKind.UNKNOWN
    val connected: Boolean = live.link == LinkState.CONNECTED

    /** Places can be asked for and led to: only on the map the game runs, and only while the PC is there to answer. */
    val canAsk: Boolean = connected && marker != null

    /** On the way to a point that was chosen here, and not to where the job or the game leads. */
    val toChosen: Boolean = route?.source == DestinationSource.USER

    /** The PC is too old to tell the next turn: the route is there, but no turn card and no voice. */
    val unguided: Boolean = route != null && !route.arrived && live.connection.guides == false

    val lightM: Float? = turn?.lightDistanceM.takeIf { showTrafficLights && route != null }
}

/** What a press on something over the map does, where that is more than [MapScreenState] alone can do. */
internal class HudActions(
    val onMaps: () -> Unit,
    val onSettings: () -> Unit,
    val onClearDestination: () -> Unit,
    val onRemoveStop: (id: Long) -> Unit,
    /** Shows the nearest stops of a kind. */
    val lookUp: (StopKind) -> Unit,
    /** Opens the details of what was pressed, or closes them. */
    val open: (MapDetail) -> Unit,
    val onVoiceOn: (Boolean) -> Unit,
) {
    val openRest: () -> Unit = { open(MapDetail.REST) }
    val openFuel: () -> Unit = { open(MapDetail.FUEL) }
    val openTrip: () -> Unit = { open(MapDetail.TRIP) }
    val openTruck: (TruckCard) -> Unit = {
        open(
            when (it) {
                TruckCard.WARNINGS -> MapDetail.WARNINGS
                TruckCard.DAMAGE -> MapDetail.DAMAGE
                TruckCard.JOB -> MapDetail.JOB
            },
        )
    }
}

/** What every part that floats over the map is made from. */
internal class Hud(
    val state: MapScreenState,
    val drive: Drive,
    /** The route as last heard of while the truck was, for the arrival and its details. */
    val trip: RouteOnMap?,
    val room: MapRoom,
    val places: HudPlaces,
    /** The directions are spoken. */
    val voiceOn: Boolean,
    val actions: HudActions,
    /** What is to be said against the map, if anything. */
    val update: MapUpdate? = null,
) {
    /**
     * The stops worth offering now, where no reading on the map is red and opens to the same. Not while already led to a chosen point or looking at one, nor beside the panel, which has
     * buttons for the same stops, and only while the PC can be asked.
     */
    val offers: List<StopKind> =
        if (drive.canAsk && state.preview == null && !room.besidePanel && !room.buttonsOver && !drive.toChosen) {
            Display.stopsToOffer(drive.readings.lowFuel, drive.readings.sleepMinutes, drive.readings.breakMinutes)
                .filterNot { drive.route?.stopsFor(it) == true || drive.readings.tells(it) }
        } else {
            emptyList()
        }

    /** The arrival can be told to forget where it leads, while the PC is there to be told. */
    val onClear: (() -> Unit)? = actions.onClearDestination.takeIf { drive.connected }
}

/** What floats over a map that has the whole screen: in its four corners, or on a narrow screen along the top and the bottom. */
@Composable
internal fun MapHud(hud: Hud, fit: HudFit, layout: MapLayout) {
    if (fit.wide) WideHud(hud, fit, layout) else UprightHud(hud, fit, layout)
}

/** Tells where the dials are. */
private fun Modifier.gauges(hud: Hud): Modifier = onPlaceInRoot {
    hud.places.gaugesTop = it.top
    hud.places.gaugesRight = it.right
}

/** Tells where the arrival is. */
private fun Modifier.arrival(hud: Hud): Modifier = onPlaceInRoot { hud.places.arrival = it }.underDetails(hud)

/** The details of the trip cover the arrival while they are open, so it is not drawn then. */
internal fun Modifier.underDetails(hud: Hud): Modifier = alpha(if (hud.state.detail == MapDetail.TRIP) 0f else 1f)

@Composable
private fun WideHud(hud: Hud, fit: HudFit, layout: MapLayout) {
    val drive = hud.drive
    val room = hud.room
    val actions = hud.actions
    MapCorners(
        clear = room.clear,
        leftInColumn = !fit.offersBeside,
        topLeft = {
            BoxWithConstraints {
                if (fit.offersBeside) {
                    val crowded = (room.besidePanel || hud.offers.isNotEmpty() || drive.notice != MapNotice.NONE || hud.update != null) && maxWidth < TurnAndOffersWidth
                    Row(Modifier.topCards(hud), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        CompositionLocalProvider(LocalSmallOverlay provides (room.minimal || crowded)) { NextTurn(hud, fit) }
                        Column(Modifier.weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(8.dp)) { Notices(hud) }
                    }
                } else {
                    TurnAndNotices(hud, fit)
                }
            }
        },
        topRight = {
            if (!room.buttonsOver) BoxWithConstraints(contentAlignment = Alignment.TopEnd) {
                if (maxHeight < room.buttonSize * 2 + ShortGap) {
                    // Not even two rows of buttons: all of them share the one along the top.
                    // Beside the panel there is not enough of it: the turn, the clock and the state have it, and
                    // the buttons wait until the panel is closed.
                    Row(Modifier.padding(end = room.clear), horizontalArrangement = Arrangement.spacedBy(ButtonGap)) {
                        if (!room.besidePanel) Box(Modifier.offset(y = -room.bleed)) { SideRow(hud) }
                        TopCluster(hud, fit, oneRow = room.besidePanel)
                    }
                } else {
                    Column(
                        Modifier.fillMaxHeight(),
                        verticalArrangement = Arrangement.spacedBy(if (fit.short) ShortGap else 12.dp),
                        horizontalAlignment = Alignment.End,
                    ) {
                        Box(Modifier.padding(end = room.clear)) { TopCluster(hud, fit) }
                        SideButtons(hud, fit, Modifier.weight(1f))
                    }
                }
            }
        },
        readings = { HudScale { GaugeCluster(drive.readings, layout, drive.fresh, actions.openFuel, dials = Modifier.gauges(hud), share = if (fit.short) SHORT_READINGS else CARD_SHARE) } },
        cards = {
            if (!room.buttonsOver) HudCards(
                drive.readings, layout, drive.fresh, hud.trip, hud.onClear, actions.openTrip, actions.openRest, actions.openFuel, actions.openTruck,
                fit.short,
                fit.low,
                // Also over the buttons.
                besidePanel = room.panelInset > 0,
                modifier = Modifier.onPlaceInRoot {
                    hud.places.cardsTop = it.top
                    hud.places.cardsLeft = it.left
                    hud.places.cardsRight = it.right
                },
                onJobPlaced = { hud.places.job = it },
                arrival = Modifier.arrival(hud),
            )
        },
        modifier = Modifier.fillMaxSize(),
    )
}

@Composable
private fun UprightHud(hud: Hud, fit: HudFit, layout: MapLayout) {
    val drive = hud.drive
    val actions = hud.actions
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        // The dials and the arrival are measured first, so a large text size takes room from the map and
        // the cards above them, never from their own lines.
        if (fit.crowded) {
            Box(Modifier.weight(1f).fillMaxWidth()) { Box(Modifier.topCards(hud)) { NextTurn(hud, fit) } }
        } else if (fit.stackTop) {
            Column(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopEnd) {
                    if (fit.sideOnTop) Box(Modifier.align(Alignment.BottomStart).offset(x = -hud.room.bleed)) { SideRow(hud, atStart = true) }
                    TopCluster(hud, fit)
                }
                TurnAndNotices(hud, fit, Modifier.fillMaxWidth())
                if (!fit.sideOnTop) SideButtons(hud, fit, Modifier.weight(1f).fillMaxWidth())
            }
        } else {
            Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                TurnAndNotices(hud, fit, Modifier.weight(1f))
                Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.End) {
                    TopCluster(hud, fit)
                    SideButtons(hud, fit, Modifier.weight(1f))
                }
            }
        }
        NarrowHud(
            drive.readings, layout, drive.fresh, hud.trip.takeUnless { fit.crowded },
            hud.onClear, actions.openTrip, actions.openRest, actions.openFuel, actions.openTruck,
            fit.short,
            tight = fit.tightTurn,
            Modifier.onPlaceInRoot {
                hud.places.cardsTop = it.top
                hud.places.cardsRight = it.right
            },
            Modifier.gauges(hud),
            Modifier.arrival(hud),
        )
    }
}

/** The readings of a phone on its side are this share of their usual size: there they would take nearly half of its width and height. */
private const val SHORT_READINGS = 0.85f

/** From this width a turn card in its usual size and the offers of a stop fit beside each other. */
private val TurnAndOffersWidth = 508.dp
