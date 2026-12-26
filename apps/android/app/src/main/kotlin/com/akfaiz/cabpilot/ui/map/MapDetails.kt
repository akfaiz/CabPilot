package com.akfaiz.cabpilot.ui.map

import androidx.compose.runtime.Composable
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.core.presentation.FuelExtras

/** The details of the card that was pressed. */
@Composable
internal fun MapDetails(hud: Hud, detail: MapDetail) {
    val drive = hud.drive
    val readings = drive.readings
    val fresh = drive.fresh
    val room = hud.room
    // Nothing to compare with once there.
    val game = drive.route?.takeUnless { it.arrived }?.game
    val close = { hud.state.detail = null }
    // As for the offer under the turn: not while already led to a chosen point.
    val findStop: (StopKind) -> (() -> Unit)? = { kind ->
        {
            close()
            hud.actions.lookUp(kind)
        }.takeIf { drive.canAsk && !drive.toChosen && !hud.state.lookingUp }
    }
    when (detail) {
        MapDetail.BREAK, MapDetail.SLEEP, MapDetail.BOTH -> detail.rest?.let { times ->
            RestDetail(
                times = times,
                readings = readings,
                fresh = fresh,
                gameTimeMinutes = drive.snapshot?.gameTimeMinutes,
                game = game,
                onFindRest = findStop(StopKind.REST),
                onDismiss = close,
                right = room::detailRight,
                bottom = room::detailBottom,
            )
        }
        MapDetail.WARNINGS -> if (readings.showsLamps) LampDetail(readings.lamps, fresh, close, room::detailRight, room::detailBottom)
        MapDetail.DAMAGE -> readings.damage?.takeIf { readings.showsDamage }?.let {
            DamageDetail(it, fresh, findStop(StopKind.REPAIR), close, room::detailRight, room::detailBottom)
        }
        MapDetail.JOB -> readings.job?.takeIf { readings.showsJob }?.let { JobDetail(it, drive.game, fresh, close, room::detailRight, room::detailBottom) }
        MapDetail.TRIP -> hud.trip?.takeUnless { it.arrived }?.let {
            TripDetail(it, fresh, drive.snapshot?.gameTimeMinutes, hud.actions.onRemoveStop.takeIf { drive.connected }, close, room::detailRight, room::detailBottom, room::arrival)
        }
        MapDetail.FUEL -> if (readings.shows(TelemetryWidget.FUEL)) FuelDetail(
            readings = readings,
            extras = FuelExtras.of(drive.vehicle),
            fresh = fresh,
            game = game,
            rangeKm = drive.vehicle?.fuelRangeKm,
            onFindFuel = findStop(StopKind.FUEL),
            onDismiss = close,
            right = room::detailRight,
            bottom = room::detailBottom,
        )
    }
}

/** What the open details are about is over: the last lamp out, the truck repaired, the job done, the trip made. */
internal fun MapDetail?.isOver(drive: Drive): Boolean = when (this) {
    MapDetail.WARNINGS -> !drive.readings.showsLamps
    MapDetail.DAMAGE -> !drive.readings.showsDamage
    MapDetail.JOB -> !drive.readings.showsJob
    MapDetail.TRIP -> drive.route?.arrived == true
    else -> false
}
