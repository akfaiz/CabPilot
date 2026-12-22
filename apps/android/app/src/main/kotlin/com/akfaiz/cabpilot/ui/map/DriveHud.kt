package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.components.ArrivalCard
import com.akfaiz.cabpilot.ui.components.GaugeCluster
import com.akfaiz.cabpilot.ui.components.HudScale
import com.akfaiz.cabpilot.ui.components.LowFuelPill
import com.akfaiz.cabpilot.ui.components.Readings
import com.akfaiz.cabpilot.ui.components.RestPill

/**
 * What floats along the bottom of the map: the dials in the left corner, and in the right one the rest that comes first
 * over the arrival. The middle stays the map's, for the road under the truck. On a screen that is not [wide] the
 * arrival takes the width under the dials instead. [gauges] and [cards] go on the two corners, so the screen can tell
 * whether they reach over its middle.
 */
@Composable
fun DriveHud(
    readings: Readings,
    fresh: Boolean,
    route: RouteOnMap?,
    onClear: (() -> Unit)?,
    wide: Boolean,
    modifier: Modifier = Modifier,
    gauges: Modifier = Modifier,
    cards: Modifier = Modifier,
) {
    HudScale {
        if (wide) {
            Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                GaugeCluster(readings, fresh, Modifier.weight(1f), gauges)
                Column(cards, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    LowFuelPill(readings, fresh)
                    RestPill(readings, fresh)
                    if (route != null) ArrivalCard(route, fresh, onClear, Modifier.widthIn(min = 190.dp, max = 280.dp))
                }
            }
        } else {
            Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                LowFuelPill(readings, fresh)
                // The speed dial stands higher than the others, so the pill has room over them.
                Box(Modifier.fillMaxWidth()) {
                    GaugeCluster(readings, fresh, Modifier.fillMaxWidth(), gauges)
                    Box(Modifier.align(Alignment.TopEnd)) { RestPill(readings, fresh) }
                }
                if (route != null) ArrivalCard(route, fresh, onClear, Modifier.fillMaxWidth())
            }
        }
    }
}
