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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.onLayoutRectChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.ui.components.InstrumentGap
import com.akfaiz.cabpilot.ui.components.InstrumentRoom
import com.akfaiz.cabpilot.ui.theme.Cab
import kotlin.math.roundToInt
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toRect

/** The corners of the map, and the room between the parts of the dashboard. */
private val MapCorner = 22.dp
private val Gap = 12.dp
private val RimWidth = 8.dp

/** The map's share of the width of a wide screen, where that is enough for the cards over it. */
private const val MAP_WIDTH = 0.3f
private val MapNarrowest = 256.dp

/** The bar of lamps is no higher than this, and lower on an upright screen, where it has a row of its own. */
private val LampsHeight = 48.dp
private val LampsUprightHeight = 40.dp

/** The gauges of an upright screen take no more than this share of its height. */
private const val PORTRAIT_GAUGE_HEIGHT = 0.24f

/** The small gauges take no more than this share of the height of an upright screen. */
private const val PORTRAIT_INSTRUMENT_HEIGHT = 0.11f

/** Where the cards leave the map of an upright screen, with the strips over it, less than [MapLeast], the gauges give way, to no less than this share of their height. */
private const val PORTRAIT_GAUGE_LEAST = 0.6f
private val MapLeast = 220.dp

/**
 * The dashboard, laid out as a truck's: the lamps in a bar along the top, the two large gauges with the small ones under
 * them, and between them a small map over what there is to say of the trip. On an upright screen the map is over the
 * lamps and the gauges, and the trip under them. The map
 * itself is drawn behind this, at the place [onMapPlaced] is told of; here its corners are rounded and what belongs to
 * it lies over it, the next [turn] along its top and the [arrival] along its bottom. [onMapCovered] is told how many
 * pixels of the top and of the bottom those take. The two gauges are always as large as each other.
 *
 * While [searching], [search] stands where the engine is, with the speed and the map still in sight; on an upright screen
 * it lies over the map, and the gauges stay. It ends over the keyboard.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DashboardLayout(
    /** The parts stand under each other, as on an upright screen; it may have less height than width left. */
    upright: Boolean,
    onMapPlaced: (Rect) -> Unit,
    onMapCovered: (MapCover) -> Unit,
    status: @Composable () -> Unit,
    buttons: @Composable () -> Unit,
    lamps: @Composable () -> Unit,
    turn: @Composable () -> Unit,
    overMapTop: @Composable () -> Unit,
    overMapStart: @Composable () -> Unit,
    overMapEnd: @Composable () -> Unit,
    speed: @Composable (size: Dp, room: Dp) -> Unit,
    engine: @Composable (size: Dp, room: Dp) -> Unit,
    /** What the small gauges ask for; null without any, when the large ones have their room. */
    instruments: InstrumentRoom?,
    speedInstruments: @Composable () -> Unit,
    engineInstruments: @Composable () -> Unit,
    trip: @Composable () -> Unit,
    arrival: @Composable () -> Unit,
    searching: Boolean,
    search: @Composable (narrow: Boolean) -> Unit,
    modifier: Modifier = Modifier,
    /** A rim around the map; null for none. */
    mapRim: Brush? = null,
    /** The panel behind everything, as it is from a place in the window on; null where it is the color of the page. */
    panel: ((Offset) -> Brush)? = null,
    /** Drawn as the map where that is not behind this; null where it is. */
    picture: (@Composable () -> Unit)? = null,
    /** What the trip's figures stand on together; null where each stands by itself. */
    tripFace: Modifier? = null,
) {
    val map: @Composable (Modifier) -> Unit = { mapModifier ->
        val page = Cab.colors.page
        var place by remember { mutableStateOf(Offset.Zero) }
        Box(mapModifier.onPlaceInRoot { place = it.topLeft.toOffset(); onMapPlaced(it.toRect()) }) {
            if (picture != null) Box(Modifier.fillMaxSize().clip(RoundedCornerShape(MapCorner))) { picture() }
            // The map's view cannot be clipped to a shape, so what is outside its round corners is painted over.
            Box(
                Modifier.fillMaxSize().drawWithCache {
                    val corners = Path().apply {
                        fillType = PathFillType.EvenOdd
                        addRect(Rect(0f, 0f, size.width, size.height))
                        addRoundRect(RoundRect(0f, 0f, size.width, size.height, CornerRadius(MapCorner.toPx())))
                    }
                    val rim = RimWidth.toPx()
                    val behind = if (picture == null) panel?.invoke(place) ?: SolidColor(page) else null
                    onDrawBehind {
                        if (behind != null) drawPath(corners, behind)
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
    val gauge: @Composable (@Composable (Dp, Dp) -> Unit) -> Unit = { content ->
        BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { content(minOf(maxWidth, maxHeight), maxWidth) }
    }
    Box(modifier.fillMaxSize()) {
        val wide = !upright
        val keyboard = WindowInsets.ime.exclude(WindowInsets.systemBars)
        val policy = remember(wide, instruments, searching, keyboard) { if (wide) wideDashboard(instruments, searching, keyboard) else uprightDashboard(instruments, searching, keyboard) }
        Layout(
            // One box for each part, in the order of [Part]: a part that shows nothing takes no room, nor a gap.
            content = {
                Box { status() }
                Box { buttons() }
                Box { lamps() }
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
                Box { speedInstruments() }
                Box { engineInstruments() }
                FlowRow(
                    tripFace ?: Modifier,
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    verticalArrangement = Arrangement.spacedBy(if (tripFace == null) 8.dp else 0.dp),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) { trip() }
            },
            measurePolicy = policy,
        )
    }
}

/** How many pixels of the map's top and bottom lie under the cards over it. */
data class MapCover(val top: Int = 0, val bottom: Int = 0)

private enum class Part { STATUS, BUTTONS, LAMPS, MAP, SPEED, ENGINE, SEARCH, SPEED_INSTRUMENTS, ENGINE_INSTRUMENTS, TRIP }

private fun List<Measurable>.part(part: Part) = this[part.ordinal]

/** What a part takes with the gap to the next; nothing for one that shows nothing. */
private fun Placeable.withGap(gap: Int) = if (height == 0) 0 else height + gap

/** How high the small gauges are under a large one of [width], in no more than [most]. */
private fun Density.heightOf(instruments: InstrumentRoom, width: Int, most: Float) =
    minOf(instruments.heightIn(width.toDp()).roundToPx(), most.roundToInt()).coerceAtLeast(0)

/** The lamps along the top; under them a side for each large gauge with its small ones, and the map between, over the trip. */
private fun wideDashboard(instruments: InstrumentRoom?, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val middle = maxOf((width * MAP_WIDTH).roundToInt(), MapNarrowest.roundToPx()).coerceAtMost(width / 2)
    val side = (width - gap * 2 - middle) / 2
    val status = parts.part(Part.STATUS).measure(Constraints(maxWidth = side, maxHeight = height))
    // On a small phone the row of them is wider than a side: the lamps then give way.
    val buttons = parts.part(Part.BUTTONS).measure(Constraints(maxWidth = (width - status.width - gap).coerceAtLeast(side), maxHeight = height))
    // Between what stands in the corners, in the middle where they leave it. The search takes the whole side.
    val lampsFrom = if (status.width == 0) 0 else status.width + gap
    val lampsTo = width - (if (searching) side else buttons.width) - gap
    val lamps = parts.part(Part.LAMPS).measure(Constraints(maxWidth = (lampsTo - lampsFrom).coerceAtLeast(0), maxHeight = LampsHeight.roundToPx()))
    val head = maxOf(status.withGap(gap), buttons.withGap(gap), lamps.withGap(gap))
    val row = (head - gap).coerceAtLeast(0)
    val room = (height - head).coerceAtLeast(0)

    val small = if (instruments != null) heightOf(instruments, side, room * instruments.share) else 0
    val inSmall = Constraints.fixed(side, small)
    val speedSmall = parts.part(Part.SPEED_INSTRUMENTS).measure(inSmall)
    val engineSmall = parts.part(Part.ENGINE_INSTRUMENTS).measure(inSmall)
    val inGauge = Constraints.fixed(side, (room - speedSmall.withGap(gap)).coerceAtLeast(0))
    val speed = parts.part(Part.SPEED).measure(inGauge)
    val engine = parts.part(Part.ENGINE).measure(inGauge)
    val trip = parts.part(Part.TRIP).measure(Constraints(minWidth = middle, maxWidth = middle, maxHeight = room / 2))
    val map = parts.part(Part.MAP).measure(Constraints.fixed(middle, room - trip.withGap(gap)))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = (height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        status.place(0, (row - status.height) / 2)
        lamps.place(((width - lamps.width) / 2).coerceAtMost(lampsTo - lamps.width).coerceAtLeast(lampsFrom), (row - lamps.height) / 2)
        speed.place(0, head)
        speedSmall.place(0, height - small)
        map.place(side + gap, head)
        trip.place(side + gap, height - trip.height)
        // Measured all the same while the search stands there, so the speed's gauge keeps its size.
        if (!searching) {
            buttons.place(width - buttons.width, (row - buttons.height) / 2)
            engine.place(width - side, head)
            engineSmall.place(width - side, height - small)
        }
        search.place(width - side, 0)
    }
}

/** One under the other: the map, the lamps, the gauges side by side with all the small ones in a row, and the trip. */
private fun uprightDashboard(instruments: InstrumentRoom?, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val whole = Constraints(maxWidth = width, maxHeight = height)
    val buttons = parts.part(Part.BUTTONS).measure(whole)
    val status = parts.part(Part.STATUS).measure(Constraints(maxWidth = (width - buttons.width - gap).coerceAtLeast(0), maxHeight = height))
    val lamps = parts.part(Part.LAMPS).measure(Constraints(maxWidth = width, maxHeight = LampsUprightHeight.roundToPx()))
    val trip = parts.part(Part.TRIP).measure(Constraints(minWidth = width, maxWidth = width, maxHeight = height))
    val head = maxOf(status.withGap(gap), buttons.withGap(gap))
    val half = (width - InstrumentGap.roundToPx()) / 2
    val small = if (instruments != null) heightOf(instruments, half, height * PORTRAIT_INSTRUMENT_HEIGHT) else 0
    val speedSmall = parts.part(Part.SPEED_INSTRUMENTS).measure(Constraints.fixed(half, small))
    val engineSmall = parts.part(Part.ENGINE_INSTRUMENTS).measure(Constraints.fixed(half, small))
    // For the map and the gauges, with the gap between them.
    val room = (height - head - lamps.withGap(gap) - speedSmall.withGap(gap) - trip.withGap(gap)).coerceAtLeast(0)
    val most = minOf(half, (height * PORTRAIT_GAUGE_HEIGHT).roundToInt())
    val gauges = minOf(most, maxOf(room - gap - MapLeast.roundToPx(), (most * PORTRAIT_GAUGE_LEAST).roundToInt()))
    val speed = parts.part(Part.SPEED).measure(Constraints.fixed(half, gauges))
    val engine = parts.part(Part.ENGINE).measure(Constraints.fixed(half, gauges))
    val map = parts.part(Part.MAP).measure(Constraints.fixed(width, (room - gap - gauges).coerceAtLeast(0)))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = width, maxHeight = minOf(head + map.height, height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        if (!searching) {
            status.place(0, (buttons.height - status.height).coerceAtLeast(0) / 2)
            buttons.place(width - buttons.width, 0)
        }
        map.place(0, head)
        val lampsTop = head + map.height + gap
        lamps.place((width - lamps.width) / 2, lampsTop)
        val gaugesTop = lampsTop + lamps.withGap(gap)
        speed.place(0, gaugesTop)
        engine.place(width - half, gaugesTop)
        val smallTop = gaugesTop + gauges + gap
        speedSmall.place(0, smallTop)
        engineSmall.place(width - half, smallTop)
        trip.place(0, height - trip.height)
        search.place(0, 0)
    }
}

/**
 * Says where this is on the screen, whenever that changes. At once: the map and its camera keep clear of these places,
 * and waiting would show them a moment out of place.
 */
internal fun Modifier.onPlaceInRoot(onPlace: (IntRect) -> Unit): Modifier =
    onLayoutRectChanged(throttleMillis = 0, debounceMillis = 0) { onPlace(it.boundsInRoot) }
