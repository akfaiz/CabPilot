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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.ui.components.Aluminium
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.InstrumentRow
import com.akfaiz.cabpilot.ui.components.JobCard
import com.akfaiz.cabpilot.ui.components.LampBar
import com.akfaiz.cabpilot.ui.components.LocalPanelStyle
import com.akfaiz.cabpilot.ui.components.LocalSmallOverlay
import com.akfaiz.cabpilot.ui.components.ModernEngine
import com.akfaiz.cabpilot.ui.components.ModernSpeed
import com.akfaiz.cabpilot.ui.components.NoticeBanner
import com.akfaiz.cabpilot.ui.components.OverlayButtonSize
import com.akfaiz.cabpilot.ui.components.RestPill
import com.akfaiz.cabpilot.ui.components.RetroEngine
import com.akfaiz.cabpilot.ui.components.RetroSpeed
import com.akfaiz.cabpilot.ui.components.RetroTripDisplay
import com.akfaiz.cabpilot.ui.components.SmallOverlayButtonBleed
import com.akfaiz.cabpilot.ui.components.TruckCard
import com.akfaiz.cabpilot.ui.components.TruckPills
import com.akfaiz.cabpilot.ui.components.instrumentRoom

/**
 * The dashboard's parts, in their places of [DashboardLayout]. [choice] is what can be done with the place looked at.
 * [picture] stands in for the map where that is not drawn behind.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DashboardHud(hud: Hud, fit: HudFit, style: DashboardStyle, leather: ((Offset) -> Brush)?, choice: PlaceChoice, picture: (@Composable () -> Unit)? = null, search: @Composable (narrow: Boolean) -> Unit) {
    val state = hud.state
    val drive = hud.drive
    val readings = drive.readings
    val fresh = drive.fresh
    val actions = hud.actions
    val places = hud.places
    val retro = style == DashboardStyle.RETRO
    // One thing at a time. A place looked at has the rest of the map.
    val looking = state.preview != null
    // On a phone on its side, and on a low one held upright, there is no room for a warning between the turn and the arrival.
    val noRoom = fit.short && drive.route != null
    val first = firstSaid(state, if (looking) emptyList() else said(hud), onlyOnce = noRoom)
    // News on a low map would cover the truck: it takes the place of the arrival until it has gone.
    val below = first?.takeIf { fit.lowMap && it.passing && drive.route != null || noRoom && (it.passing || it.lasting) }
    // The words beside the gauges grow less than elsewhere: every line more is taken from the gauges and the map.
    val words = Density(hud.room.density.density, minOf(hud.room.density.fontScale, DashboardFontScale))
    CompositionLocalProvider(LocalDensity provides words) {
        DashboardLayout(
            upright = hud.room.upright,
            onMapPlaced = { places.mapSlot = it },
            onMapCovered = { places.mapCover = it },
            modifier = Modifier.onPlaceInRoot { places.dashboardBottom = it.bottom },
            status = {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Clock(hud, fit)
                    StateChip(hud)
                }
            },
            buttons = {
                // On a phone on its side every bit of height is the gauges'.
                if (fit.lowMap) CompositionLocalProvider(LocalSmallOverlay provides true) {
                    Row(Modifier.offset(x = SmallOverlayButtonBleed)) {
                        VoiceButton(hud, visible = !looking)
                        Appear(!looking) { CompassButton(state) }
                        PlaceButtons(hud)
                    }
                } else PlaceButtonsRow(hud)
            },
            lamps = { LampBar(readings, fresh, style) { actions.openTruck(TruckCard.WARNINGS) } },
            turn = { CompositionLocalProvider(LocalSmallOverlay provides fit.compact) { NextTurn(hud, fit) } },
            // Under the turn and clear of the truck and the buttons. The offers of a stop are not here: the card
            // of what runs out opens to the same button.
            overMapTop = {
                CompositionLocalProvider(LocalSmallOverlay provides fit.compact) {
                    // There is no room for one under the lanes on a low map.
                    val top = first?.takeIf { below == null }?.takeUnless { fit.lowMap && drive.turn?.lanes?.isNotEmpty() == true }
                    Column(Modifier.padding(end = if (fit.wide) 0.dp else OverlayButtonSize + ButtonGap)) {
                        Banner(top?.words, top?.problem == true, action = top?.action)
                    }
                }
            },
            // In the bottom corners of the map, over the arrival and clear of the truck in the middle.
            overMapStart = { CompositionLocalProvider(LocalSmallOverlay provides true) { RecenterButton(hud, visible = !looking) } },
            overMapEnd = {
                // The map is small: its buttons are too.
                if (!fit.lowMap) CompositionLocalProvider(LocalSmallOverlay provides true) {
                    val both: @Composable () -> Unit = {
                        VoiceButton(hud, visible = !looking)
                        Appear(!looking) { CompassButton(state) }
                    }
                    // On an upright screen the map is wide but low: one over the other they would reach the turn's strip.
                    if (fit.wide) Column { both() } else Row { both() }
                }
            },
            mapRim = Aluminium.takeIf { retro },
            panel = leather,
            picture = picture,
            tripFace = RetroTripDisplay.takeIf { retro },
            speed = { size, room -> if (retro) RetroSpeed(readings, size, room, fresh) else ModernSpeed(readings, size, fresh) },
            engine = { size, _ -> if (retro) RetroEngine(readings, size, fresh) else ModernEngine(readings, size, fresh) },
            instruments = instrumentRoom(readings, style).takeUnless { fit.crowded },
            speedInstruments = { if (!fit.crowded) InstrumentRow(readings, bySpeed = true, style, fresh, actions.openFuel) },
            engineInstruments = { if (!fit.crowded) InstrumentRow(readings, bySpeed = false, style, fresh, actions.openFuel) },
            trip = {
                // A place looked at has the room of the trip too.
                if (!looking && !fit.crowded) HudScale {
                    CompositionLocalProvider(LocalPanelStyle provides style) {
                        RestPill(readings, fresh, actions.openRest, brief = true)
                        TruckPills(readings, fresh, actions.openTruck, cards = if (fit.lowMap) listOf(TruckCard.DAMAGE, TruckCard.JOB) else listOf(TruckCard.DAMAGE), jobTime = true)
                        if (!fit.lowMap) JobCard(readings, fresh, { actions.openTruck(TruckCard.JOB) }, Modifier.widthIn(max = 280.dp))
                    }
                }
            },
            arrival = {
                val looked = state.preview
                if (looked != null) {
                    HudScale { PlaceStrip(looked, choice, brief = fit.short) }
                } else if (hud.trip != null) {
                    HudScale {
                        CompositionLocalProvider(LocalSmallOverlay provides fit.compact) {
                            AnimatedContent(below?.words, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(140)) }, contentAlignment = Alignment.BottomStart, label = "dashboardNews") { told ->
                                if (told != null) NoticeBanner(told, Modifier.fillMaxWidth().padding(top = 8.dp))
                                else ArrivalCard(hud.trip, fresh, hud.onClear, actions.openTrip, Modifier.fillMaxWidth().padding(top = 8.dp).underDetails(hud), brief = true, strip = true)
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
