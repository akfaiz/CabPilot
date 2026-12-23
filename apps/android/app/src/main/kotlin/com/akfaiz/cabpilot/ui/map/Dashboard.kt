package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.ui.theme.Cab

/** The corners of the small map, and the room between the parts of the dashboard. */
private val MapCorner = 22.dp
private val Gap = 12.dp
private val RimWidth = 8.dp

/** The map's share of a wide screen against one side's. */
private const val MAP_WEIGHT = 0.95f

/** The gauges of an upright screen take no more than this share of its height. */
private const val PORTRAIT_GAUGE_HEIGHT = 0.22f

/**
 * The dashboard: two large gauges with a small map between them, or, on an upright screen, the map over the two. The map
 * itself is drawn behind this, at the place [onMapPlaced] is told of; here its corners are rounded and what belongs to
 * it lies over it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DashboardLayout(
    onMapPlaced: (Rect) -> Unit,
    status: @Composable () -> Unit,
    buttons: @Composable () -> Unit,
    turn: @Composable () -> Unit,
    overMapTop: @Composable () -> Unit,
    overMapBottom: @Composable () -> Unit,
    speed: @Composable (Dp) -> Unit,
    engine: @Composable (Dp) -> Unit,
    truck: @Composable () -> Unit,
    times: @Composable () -> Unit,
    arrival: @Composable () -> Unit,
    /** A rim around the small map; null for none. */
    mapRim: Brush? = null,
) {
    val map: @Composable (Modifier) -> Unit = { mapModifier ->
        val page = Cab.colors.page
        Box(mapModifier.onGloballyPositioned { onMapPlaced(it.boundsInRoot()) }) {
            // The map's view cannot be clipped to a shape, so what is outside its round corners is painted over.
            Box(
                Modifier.fillMaxSize().drawWithCache {
                    val corners = Path().apply {
                        fillType = PathFillType.EvenOdd
                        addRect(Rect(0f, 0f, size.width, size.height))
                        addRoundRect(RoundRect(0f, 0f, size.width, size.height, CornerRadius(MapCorner.toPx())))
                    }
                    val rim = RimWidth.toPx()
                    onDrawBehind {
                        drawPath(corners, page)
                        if (mapRim != null) {
                            val inner = Size(size.width - rim, size.height - rim)
                            drawRoundRect(mapRim, Offset(rim / 2, rim / 2), inner, CornerRadius(MapCorner.toPx() - rim / 2), style = Stroke(rim))
                        }
                    }
                },
            )
            val inset = if (mapRim == null) 8.dp else RimWidth + 6.dp
            Box(Modifier.align(Alignment.TopCenter).padding(inset)) { overMapTop() }
            Box(Modifier.align(Alignment.BottomEnd).padding(inset)) { overMapBottom() }
        }
    }
    val cards: @Composable (Modifier, Alignment.Horizontal, @Composable () -> Unit) -> Unit = { cardsModifier, side, content ->
        FlowRow(cardsModifier, horizontalArrangement = Arrangement.spacedBy(8.dp, side), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
    }
    val gauge: @Composable (Modifier, @Composable (Dp) -> Unit) -> Unit = { gaugeModifier, content ->
        BoxWithConstraints(gaugeModifier, contentAlignment = Alignment.Center) { content(minOf(maxWidth, maxHeight)) }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (maxWidth > maxHeight) {
            // The buttons are taller than the status beside them: both sides take that height, so the two gauges match.
            var headerHeight by remember { mutableIntStateOf(0) }
            val header = with(LocalDensity.current) { headerHeight.toDp() }
            Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(Gap)) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Gap)) {
                    Box(Modifier.heightIn(min = header)) { status() }
                    gauge(Modifier.weight(1f).fillMaxWidth(), speed)
                    cards(Modifier.fillMaxWidth(), Alignment.Start, truck)
                }
                Column(Modifier.weight(MAP_WEIGHT), verticalArrangement = Arrangement.spacedBy(Gap)) {
                    turn()
                    map(Modifier.weight(1f).fillMaxWidth())
                    arrival()
                }
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(Gap)) {
                    Box(Modifier.onSizeChanged { headerHeight = it.height }) { buttons() }
                    gauge(Modifier.weight(1f).fillMaxWidth(), engine)
                    cards(Modifier.fillMaxWidth(), Alignment.End, times)
                }
            }
        } else {
            val gaugeHeight = minOf((maxWidth - Gap) / 2, maxHeight * PORTRAIT_GAUGE_HEIGHT)
            Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(Gap)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Gap)) {
                    Box(Modifier.weight(1f)) { status() }
                    buttons()
                }
                turn()
                map(Modifier.weight(1f).fillMaxWidth())
                Row(Modifier.fillMaxWidth().height(gaugeHeight), horizontalArrangement = Arrangement.spacedBy(Gap)) {
                    gauge(Modifier.weight(1f).height(gaugeHeight), speed)
                    gauge(Modifier.weight(1f).height(gaugeHeight), engine)
                }
                cards(Modifier.fillMaxWidth(), Alignment.CenterHorizontally) {
                    truck()
                    times()
                }
                arrival()
            }
        }
    }
}
