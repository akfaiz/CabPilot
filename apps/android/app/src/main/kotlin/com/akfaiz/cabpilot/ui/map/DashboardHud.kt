package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.ui.components.Aluminium
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.CockpitEngine
import com.akfaiz.cabpilot.ui.components.CockpitRow
import com.akfaiz.cabpilot.ui.components.CockpitSpeed
import com.akfaiz.cabpilot.ui.components.HeadingTape
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.InstrumentRow
import com.akfaiz.cabpilot.ui.components.JobCard
import com.akfaiz.cabpilot.ui.components.LampBar
import com.akfaiz.cabpilot.ui.components.LocalDashboardStyle
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.ModernEngine
import com.akfaiz.cabpilot.ui.components.ModernSpeed
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.RestPill
import com.akfaiz.cabpilot.ui.components.RetroEngine
import com.akfaiz.cabpilot.ui.components.RetroSpeed
import com.akfaiz.cabpilot.ui.components.RetroTripDisplay
import com.akfaiz.cabpilot.ui.components.SignEngine
import com.akfaiz.cabpilot.ui.components.SignRow
import com.akfaiz.cabpilot.ui.components.SignSpeed
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonBleed
import com.akfaiz.cabpilot.ui.components.TruckCard
import com.akfaiz.cabpilot.ui.components.TruckPills
import com.akfaiz.cabpilot.ui.components.VfdEngine
import com.akfaiz.cabpilot.ui.components.VfdInstruments
import com.akfaiz.cabpilot.ui.components.VfdSpeed
import com.akfaiz.cabpilot.ui.components.hasBottomRow
import com.akfaiz.cabpilot.ui.components.instrumentRoom
import com.akfaiz.cabpilot.ui.components.shownInstruments
import com.akfaiz.cabpilot.ui.components.vfdRule
import com.akfaiz.cabpilot.ui.theme.Cab

/**
 * The dashboard's parts, in their places of [DashboardLayout]. [choice] is what can be done with the place looked at.
 * [picture] stands in for the map where that is not drawn behind.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DashboardHud(hud: Hud, fit: HudFit, style: DashboardStyle, leather: ((Offset) -> Brush)?, choice: PlaceChoice, picture: (@Composable () -> Unit)? = null, search: @Composable () -> Unit) {
    val state = hud.state
    val drive = hud.drive
    val readings = drive.readings
    val fresh = drive.fresh
    val actions = hud.actions
    val places = hud.places
    val retro = style == DashboardStyle.RETRO
    val signs = style == DashboardStyle.SIGNS
    val cockpit = style == DashboardStyle.COCKPIT
    // The map of these two is large enough for its own buttons, and has the cards on its left.
    val largeMap = signs || cockpit
    val vfd = if (style != DashboardStyle.VFD) null else VfdParts(
        engine = readings.shows(TelemetryWidget.ENGINE),
        speed = listOf(TelemetryWidget.SPEED, TelemetryWidget.GEAR).any(readings::shows) || readings.limit != null && readings.shows(TelemetryWidget.SPEED_LIMIT),
        instruments = readings.shownInstruments.isNotEmpty(),
    )
    // In a narrow window, or beside an open panel, that map is as small as the others' always are.
    val narrowMap = largeMap && (hud.room.sideOpen || with(hud.room.density) { hud.room.screen.width.toDp() } < LargeMapWindow)
    // Beside a panel that of the VFD keeps its buttons, which small cards leave room for.
    val smallOnMap = fit.lowMap || narrowMap || vfd != null && hud.room.sideOpen || cockpit && fit.short
    val around = LargeMapParts(
        speed = readings.shows(TelemetryWidget.SPEED) || readings.limit != null && readings.shows(TelemetryWidget.SPEED_LIMIT),
        engine = readings.shows(TelemetryWidget.ENGINE) || readings.shows(TelemetryWidget.GEAR),
        row = readings.hasBottomRow(),
    )
    // One thing at a time. A place looked at has the rest of the map.
    val looking = state.preview != null
    // On a phone on its side there is no room for a warning between the turn and the arrival.
    val noRoom = fit.short && drive.route != null
    val first = firstSaid(state, if (looking) emptyList() else said(hud), onlyOnce = noRoom)
    // News on a low map would cover the truck: it takes the place of the arrival until it has gone.
    val below = first?.takeIf { fit.lowMap && it.passing && drive.route != null || noRoom && (it.passing || it.lasting) }
    // On a phone on its side the arrival stands under the map, and not on it: clear of what is over it on the map, or of the times under it.
    val arrivalRoom = if (largeMap) Modifier else if (fit.short) Modifier.padding(bottom = 6.dp) else Modifier.padding(top = 8.dp)
    // The words beside the gauges grow less than elsewhere: every line more is taken from the gauges and the map.
    val words = Density(hud.room.density.density, minOf(hud.room.density.fontScale, DashboardFontScale))
    // Where the times have no room for the job's in their row it is only its picture: a second row would be taken from the map.
    val width = with(words) { hud.room.screen.width.toDp() } - EdgeMargin * 2
    val jobTime = !fit.short || !hud.room.sideOpen && width / 2 >= timesRoom(words.fontScale)
    CompositionLocalProvider(LocalDensity provides words) {
        DashboardLayout(
            low = fit.short,
            onMapPlaced = { places.mapSlot = it },
            onMapCovered = { places.mapCover = it },
            modifier = Modifier.onPlaceInRoot { places.dashboardBottom = it.bottom },
            status = {
                if (cockpit) Column {
                    Clock(hud, fit)
                    StateChip(hud)
                } else FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                    Clock(hud, fit)
                    StateChip(hud)
                }
            },
            buttons = {
                // On a phone on its side every bit of height is the gauges'.
                if (fit.lowMap) CompositionLocalProvider(LocalSmallOverlay provides true) {
                    Row(Modifier.offset(x = SmallOverlayButtonBleed)) {
                        if (!largeMap) {
                            VoiceButton(hud, visible = !looking)
                            Appear(!looking) { CompassButton(state) }
                        }
                        PlaceButtons(hud)
                    }
                } else PlaceButtonsRow(hud)
            },
            lamps = { LampBar(readings, fresh, style) { actions.openTruck(TruckCard.WARNINGS) } },
            // The card of a place looked at is taller than the arrival: where they share the left of the map the turn over it makes room.
            turn = { CompositionLocalProvider(LocalSmallOverlay provides (smallOnMap || largeMap && looking)) { NextTurn(hud, fit) } },
            // Under the turn and clear of the truck and the buttons. The offers of a stop are not here: the card
            // of what runs out opens to the same button.
            overMapTop = {
                CompositionLocalProvider(LocalSmallOverlay provides smallOnMap) {
                    // There is no room for one under the lanes on a low map.
                    val top = first?.takeIf { below == null }?.takeUnless { fit.lowMap && drive.turn?.lanes?.isNotEmpty() == true }
                    Banner(top?.words, top?.problem == true, action = top?.action)
                }
            },
            // In the bottom corners of the map, over the arrival and clear of the truck in the middle.
            overMapStart = { CompositionLocalProvider(LocalSmallOverlay provides (smallOnMap || !signs)) { RecenterButton(hud, visible = !looking) } },
            overMapEnd = {
                // On a small map its buttons are small too. On one that is low as well there is no room for them beside the cards.
                val shown = if (largeMap) !(fit.short && narrowMap) else !fit.lowMap
                if (shown) CompositionLocalProvider(LocalSmallOverlay provides (smallOnMap || !signs)) {
                    Column(verticalArrangement = Arrangement.spacedBy(if (signs && !smallOnMap) ButtonGap else 0.dp)) {
                        VoiceButton(hud, visible = !looking)
                        Appear(!looking) { CompassButton(state) }
                    }
                }
            },
            mapFrame = when (style) {
                DashboardStyle.MODERN -> null
                DashboardStyle.RETRO -> MapFrame(Aluminium, 8.dp)
                DashboardStyle.SIGNS -> MapFrame(SolidColor(Cab.colors.edge), 5.dp, corner = 16.dp)
                DashboardStyle.VFD -> MapFrame(SolidColor(Cab.colors.edge), 1.5.dp, corner = 7.dp)
                DashboardStyle.COCKPIT -> MapFrame(SolidColor(Cab.colors.edge), 1.5.dp, corner = 3.dp)
            },
            panel = leather,
            picture = picture,
            tripFace = RetroTripDisplay.takeIf { retro },
            speed = { size, room ->
                when (style) {
                    DashboardStyle.MODERN -> ModernSpeed(readings, size, fresh)
                    DashboardStyle.RETRO -> RetroSpeed(readings, size, room, fresh)
                    DashboardStyle.SIGNS -> SignSpeed(readings, fresh)
                    DashboardStyle.VFD -> if (vfd?.speed == true) VfdSpeed(readings, fresh, ruled = vfd.engine)
                    DashboardStyle.COCKPIT -> CockpitSpeed(readings, fresh)
                }
            },
            engine = { size, _ ->
                when (style) {
                    DashboardStyle.MODERN -> ModernEngine(readings, size, fresh)
                    DashboardStyle.RETRO -> RetroEngine(readings, size, fresh)
                    DashboardStyle.SIGNS -> SignEngine(readings, fresh)
                    DashboardStyle.VFD -> if (vfd?.engine == true) VfdEngine(readings, fresh)
                    DashboardStyle.COCKPIT -> CockpitEngine(readings, fresh)
                }
            },
            instruments = instrumentRoom(readings, style),
            speedInstruments = {
                if (vfd != null) VfdInstruments(shownInstruments(readings, actions.openFuel), readings.electric, fresh, ruled = vfd.engine || vfd.speed)
                else InstrumentRow(readings, bySpeed = true, style, fresh, actions.openFuel)
            },
            engineInstruments = { InstrumentRow(readings, bySpeed = false, style, fresh, actions.openFuel) },
            signs = around.takeIf { signs },
            vfd = vfd,
            cockpit = around.takeIf { cockpit },
            heading = { HeadingTape(hud.drive.marker?.bearingDegrees, fresh) },
            // What tells of a place looked at is wider than the arrival, and the place itself is what must be seen.
            centred = cockpit && !looking,
            trip = {
                if (signs) SignRow(readings, fresh, actions.openFuel, actions.openRest, actions.openTruck)
                else if (cockpit) CockpitRow(readings, fresh, actions.openFuel, actions.openRest, actions.openTruck)
                // A place looked at has the room of the trip too.
                else if (!looking) HudScale {
                    CompositionLocalProvider(LocalDashboardStyle provides style, LocalSmallOverlay provides fit.lowMap) {
                        RestPill(readings, fresh, actions.openRest, brief = true)
                        TruckPills(readings, fresh, actions.openTruck, cards = if (fit.lowMap) listOf(TruckCard.DAMAGE, TruckCard.JOB) else listOf(TruckCard.DAMAGE), jobTime = jobTime)
                        if (!fit.lowMap) JobCard(readings, fresh, { actions.openTruck(TruckCard.JOB) }, if (vfd == null) Modifier.widthIn(max = 280.dp) else Modifier.fillMaxWidth().then(if (readings.restFigures > 0 || readings.showsDamage) Modifier.vfdRule() else Modifier))
                    }
                }
            },
            arrival = {
                val looked = state.preview
                if (looked != null) {
                    HudScale { PlaceStrip(looked, choice, brief = fit.short) }
                } else if (hud.trip != null) {
                    HudScale {
                        CompositionLocalProvider(LocalSmallOverlay provides smallOnMap) {
                            AnimatedContent(below?.words, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(140)) }, contentAlignment = Alignment.BottomStart, label = "dashboardNews") { told ->
                                if (told != null) NoticeBanner(told, Modifier.fillMaxWidth().then(arrivalRoom))
                                else ArrivalCard(hud.trip, fresh, hud.onClear, actions.openTrip, Modifier.fillMaxWidth().then(arrivalRoom).underDetails(hud), brief = true, strip = true)
                            }
                        }
                    }
                }
            },
            searching = hud.room.sideOpen,
            search = search,
        )
    }
}

/** How much the text size chosen on the device makes of the dashboard's words. */
private const val DashboardFontScale = 1.25f

/** From this width of the window a large map has room for its cards beside the truck. */
private val LargeMapWindow = 700.dp
