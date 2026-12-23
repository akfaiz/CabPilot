package com.akfaiz.cabpilot.ui.map

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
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
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.ui.theme.Cab
import kotlin.math.roundToInt

/** The corners of the map, and the room between the parts of the dashboard. */
private val MapCorner = 22.dp
private val Gap = 12.dp
private val RimWidth = 8.dp

/** The map's share of a wide screen against one side's. */
private const val MAP_WEIGHT = 0.95f

/** The gauges of an upright screen take no more than this share of its height. */
private const val PORTRAIT_GAUGE_HEIGHT = 0.22f

/** Where the cards leave the map of an upright screen, with the strips over it, less than [MapLeast], the gauges give way, to no less than this share of their height. */
private const val PORTRAIT_GAUGE_LEAST = 0.6f
private val MapLeast = 250.dp

/**
 * The dashboard: two large gauges with a map between them, or, on an upright screen, the map over the two. The map
 * itself is drawn behind this, at the place [onMapPlaced] is told of; here its corners are rounded and what belongs to
 * it lies over it, the next [turn] along its top and the [arrival] along its bottom. [onMapCovered] is told how many
 * pixels of the top and of the bottom those take. The two gauges are always as large as each other, whatever the cards
 * under each of them take.
 *
 * While [searching], [search] stands where the engine is, with the speed and the map still in sight; on an upright screen
 * it lies over the map, and the gauges stay. It ends over the keyboard.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DashboardLayout(
    onMapPlaced: (Rect) -> Unit,
    onMapCovered: (MapCover) -> Unit,
    status: @Composable () -> Unit,
    buttons: @Composable () -> Unit,
    turn: @Composable () -> Unit,
    overMapTop: @Composable () -> Unit,
    overMapStart: @Composable () -> Unit,
    overMapEnd: @Composable () -> Unit,
    speed: @Composable (size: Dp, room: Dp) -> Unit,
    engine: @Composable (size: Dp, room: Dp) -> Unit,
    truck: @Composable () -> Unit,
    times: @Composable () -> Unit,
    arrival: @Composable () -> Unit,
    searching: Boolean,
    search: @Composable (narrow: Boolean) -> Unit,
    modifier: Modifier = Modifier,
    /** A rim around the map; null for none. */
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
            val insetPx = with(LocalDensity.current) { inset.roundToPx() }
            var cover by remember { mutableStateOf(MapCover()) }
            fun covered(now: MapCover) {
                cover = now
                onMapCovered(now)
            }
            // What shows nothing has no height, and covers nothing.
            fun reach(height: Int) = if (height == 0) 0 else height + insetPx
            Column(Modifier.align(Alignment.TopStart).padding(inset).onSizeChanged { covered(cover.copy(top = reach(it.height))) }) {
                turn()
                overMapTop()
            }
            Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(inset)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.Bottom) {
                    Box { overMapStart() }
                    Box { overMapEnd() }
                }
                Box(Modifier.onSizeChanged { covered(cover.copy(bottom = reach(it.height))) }) { arrival() }
            }
        }
    }
    val cards: @Composable (Modifier, Alignment.Horizontal, @Composable () -> Unit) -> Unit = { cardsModifier, side, content ->
        FlowRow(cardsModifier, horizontalArrangement = Arrangement.spacedBy(8.dp, side), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
    }
    val gauge: @Composable (@Composable (Dp, Dp) -> Unit) -> Unit = { content ->
        BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { content(minOf(maxWidth, maxHeight), maxWidth) }
    }
    BoxWithConstraints(modifier.fillMaxSize()) {
        val wide = maxWidth > maxHeight
        val keyboard = WindowInsets.ime.exclude(WindowInsets.systemBars)
        val policy = remember(wide, searching, keyboard) { if (wide) wideDashboard(searching, keyboard) else uprightDashboard(searching, keyboard) }
        Layout(
            // One box for each part, in the order of [Part]: a part that shows nothing takes no room, nor a gap.
            content = {
                Box { status() }
                Box { buttons() }
                map(Modifier.fillMaxSize())
                Box { gauge(speed) }
                Box { gauge(engine) }
                // The keyboard is seen to by the layout.
                Box(Modifier.consumeWindowInsets(WindowInsets.ime)) {
                    AnimatedVisibility(
                        visible = searching,
                        enter = slideInHorizontally(tween(240)) { it / 3 } + fadeIn(tween(200)),
                        exit = fadeOut(tween(120)),
                    ) { search(wide) }
                }
                if (wide) {
                    cards(Modifier, Alignment.Start, truck)
                    cards(Modifier, Alignment.End, times)
                } else {
                    cards(Modifier.fillMaxWidth(), Alignment.CenterHorizontally) {
                        truck()
                        times()
                    }
                }
            },
            measurePolicy = policy,
        )
    }
}

/** How many pixels of the map's top and bottom lie under the cards over it. */
data class MapCover(val top: Int = 0, val bottom: Int = 0)

/** An upright screen has no [TIMES]: its cards are all in [TRUCK]. */
private enum class Part { STATUS, BUTTONS, MAP, SPEED, ENGINE, SEARCH, TRUCK, TIMES }

private fun List<Measurable>.part(part: Part) = this[part.ordinal]

/** What a part takes with the gap to the next; nothing for one that shows nothing. */
private fun Placeable.withGap(gap: Int) = if (height == 0) 0 else height + gap

/** A side for each gauge, with what stands over and under it, and the map between them. */
private fun wideDashboard(searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val side = ((width - gap * 2) / (2 + MAP_WEIGHT)).roundToInt()
    val middle = width - gap * 2 - side * 2
    val inSide = Constraints(maxWidth = side, maxHeight = height)
    val status = parts.part(Part.STATUS).measure(inSide)
    val buttons = parts.part(Part.BUTTONS).measure(inSide)
    val truck = parts.part(Part.TRUCK).measure(inSide)
    val times = parts.part(Part.TIMES).measure(inSide)
    // The side with more over or under its gauge says how large both are.
    val head = maxOf(status.withGap(gap), buttons.withGap(gap))
    val foot = maxOf(truck.withGap(gap), times.withGap(gap))
    val inGauge = Constraints.fixed(side, (height - head - foot).coerceAtLeast(0))
    val speed = parts.part(Part.SPEED).measure(inGauge)
    val engine = parts.part(Part.ENGINE).measure(inGauge)
    val map = parts.part(Part.MAP).measure(Constraints.fixed(middle, height))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = (height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        status.place(0, 0)
        speed.place(0, head)
        truck.place(0, height - truck.height)
        map.place(side + gap, 0)
        // Measured all the same while the search stands there, so the speed's gauge keeps its size.
        if (!searching) {
            buttons.place(width - buttons.width, 0)
            engine.place(width - side, head)
            times.place(width - times.width, height - times.height)
        }
        search.place(width - side, 0)
    }
}

/** One under the other: the map, the gauges side by side and all the cards. */
private fun uprightDashboard(searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val whole = Constraints(maxWidth = width, maxHeight = height)
    val buttons = parts.part(Part.BUTTONS).measure(whole)
    val status = parts.part(Part.STATUS).measure(Constraints(maxWidth = (width - buttons.width - gap).coerceAtLeast(0), maxHeight = height))
    val cards = parts.part(Part.TRUCK).measure(whole)
    val head = maxOf(status.withGap(gap), buttons.withGap(gap))
    // For the map and the gauges, with the gap between them.
    val room = (height - head - cards.withGap(gap)).coerceAtLeast(0)
    val half = (width - gap) / 2
    val most = minOf(half, (height * PORTRAIT_GAUGE_HEIGHT).roundToInt())
    val gauges = minOf(most, maxOf(room - gap - MapLeast.roundToPx(), (most * PORTRAIT_GAUGE_LEAST).roundToInt()))
    val speed = parts.part(Part.SPEED).measure(Constraints.fixed(half, gauges))
    val engine = parts.part(Part.ENGINE).measure(Constraints.fixed(half, gauges))
    val map = parts.part(Part.MAP).measure(Constraints.fixed(width, (room - gap - gauges).coerceAtLeast(0)))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = width, maxHeight = minOf(head + map.height, height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        if (!searching) {
            status.place(0, 0)
            buttons.place(width - buttons.width, 0)
        }
        map.place(0, head)
        val gaugesTop = head + map.height + gap
        speed.place(0, gaugesTop)
        engine.place(width - half, gaugesTop)
        cards.place(0, height - cards.height)
        search.place(0, 0)
    }
}
