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
import com.akfaiz.cabpilot.ui.components.InstrumentRoom
import com.akfaiz.cabpilot.ui.theme.Cab
import kotlin.math.roundToInt
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toRect

/** The corners of the map, and the room between the parts of the dashboard. */
private val MapCorner = 22.dp
private val Gap = 12.dp
private val RimWidth = 8.dp

/** The map's share of the width, where that is enough for the cards over it. */
private const val MAP_WIDTH = 0.3f
private val MapNarrowest = 256.dp

/**
 * Its share on a phone on its side, as the low gauges there leave room beside them; more, up to half, where the three times left need it
 * to share one row under the map: this for their pictures, and this for their words at the normal text size.
 */
private const val LOW_MAP_WIDTH = 0.42f
private val TimesPictures = 136.dp
private val TimesWords = 200.dp

/** How wide the three times are in one row. */
internal fun timesRoom(fontScale: Float): Dp = TimesPictures + TimesWords * fontScale

/** What stands under the map takes no more than this share of the height, and more on a phone on its side, with the arrival there. */
private const val TRIP_HEIGHT = 0.5f
private const val LOW_TRIP_HEIGHT = 0.6f

/** The bar of lamps is no higher than this. */
private val LampsHeight = 48.dp

/**
 * The dashboard, laid out as a truck's: the lamps in a bar along the top, the two large gauges with the small ones under
 * them, and between them a small map over what there is to say of the trip. It is always wider than high ([LandscapeOnly]): in an
 * upright window, where Android allows one all the same, its parts stand as they do elsewhere. The map itself is
 * drawn behind this, at the place [onMapPlaced] is told of; here its corners are rounded and what belongs to it lies over it, the next [turn] along its top and the [arrival] along its bottom. [onMapCovered] is told how many
 * pixels of the top and of the bottom those take. The two gauges are always as large as each other. On a [low] screen, a phone on its
 * side, the map is wider and the [arrival] stands under it, so that the road ahead is seen.
 *
 * While [searching], [search] stands where the engine is, with the speed and the map still in sight. It ends over the keyboard.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DashboardLayout(
    low: Boolean,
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
    search: @Composable () -> Unit,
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
                // With nothing over its bottom the truck still keeps off the edge.
                Box(Modifier.onSizeChanged { covered(cover.copy(bottom = if (low) insetPx * 2 else reach(it.height))) }) { if (!low) arrival() }
            }
        }
    }
    val gauge: @Composable (@Composable (Dp, Dp) -> Unit) -> Unit = { content ->
        BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { content(minOf(maxWidth, maxHeight), maxWidth) }
    }
    Box(modifier.fillMaxSize()) {
        val keyboard = WindowInsets.ime.exclude(WindowInsets.systemBars)
        val policy = remember(low, instruments, searching, keyboard) { dashboardPolicy(low, instruments, searching, keyboard) }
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
                    ) { search() }
                }
                Box { speedInstruments() }
                Box { engineInstruments() }
                Column {
                    if (low) arrival()
                    FlowRow(
                        (tripFace ?: Modifier).fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                        verticalArrangement = Arrangement.spacedBy(if (tripFace == null) 8.dp else 0.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) { trip() }
                }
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

/** How wide the map between the gauges is, and what that leaves for each side. */
private fun Density.middle(width: Int, wider: Boolean): Int {
    val least = if (wider) timesRoom(fontScale) else MapNarrowest
    return maxOf((width * (if (wider) LOW_MAP_WIDTH else MAP_WIDTH)).roundToInt(), least.roundToPx()).coerceAtMost(width / 2)
}

private fun Density.side(width: Int, wider: Boolean) = (width - Gap.roundToPx() * 2 - middle(width, wider)) / 2

/** The row along the top: the status and the buttons in its corners, and the lamps between them. */
private class TopRow(private val status: Placeable, private val buttons: Placeable, private val lamps: Placeable, private val lampsAt: Int, gap: Int) {
    /** What it takes of the height, with the gap under it. */
    val height = maxOf(status.withGap(gap), buttons.withGap(gap), lamps.withGap(gap))
    private val row = (height - gap).coerceAtLeast(0)

    fun Placeable.PlacementScope.place(width: Int, withButtons: Boolean) {
        status.place(0, (row - status.height) / 2)
        lamps.place(lampsAt, (row - lamps.height) / 2)
        if (withButtons) buttons.place(width - buttons.width, (row - buttons.height) / 2)
    }
}

/** The status is no wider than a [side]; while [searching] the search has the whole other one, and the lamps keep out of it. */
private fun Density.topRow(parts: List<Measurable>, constraints: Constraints, side: Int, searching: Boolean): TopRow {
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val status = parts.part(Part.STATUS).measure(Constraints(maxWidth = side, maxHeight = height))
    // On a small phone the row of them is wider than a side: the lamps then give way.
    val buttons = parts.part(Part.BUTTONS).measure(Constraints(maxWidth = (width - status.width - gap).coerceAtLeast(side), maxHeight = height))
    // Between what stands in the corners, in the middle where they leave it.
    val from = if (status.width == 0) 0 else status.width + gap
    val to = width - (if (searching) side else buttons.width) - gap
    val lamps = parts.part(Part.LAMPS).measure(Constraints(maxWidth = (to - from).coerceAtLeast(0), maxHeight = LampsHeight.roundToPx()))
    return TopRow(status, buttons, lamps, ((width - lamps.width) / 2).coerceAtMost(to - lamps.width).coerceAtLeast(from), gap)
}

/** The lamps along the top; under them a side for each large gauge with its small ones, and the map between, over the trip. */
private fun dashboardPolicy(low: Boolean, instruments: InstrumentRoom?, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    // The search needs its side as wide as it is elsewhere.
    val wider = low && !searching
    val middle = middle(width, wider)
    val side = side(width, wider)
    val top = topRow(parts, constraints, side, searching)
    val head = top.height
    val room = (height - head).coerceAtLeast(0)

    val small = if (instruments != null) heightOf(instruments, side, room * instruments.share) else 0
    val inSmall = Constraints.fixed(side, small)
    val speedSmall = parts.part(Part.SPEED_INSTRUMENTS).measure(inSmall)
    val engineSmall = parts.part(Part.ENGINE_INSTRUMENTS).measure(inSmall)
    val inGauge = Constraints.fixed(side, (room - speedSmall.withGap(gap)).coerceAtLeast(0))
    val speed = parts.part(Part.SPEED).measure(inGauge)
    val engine = parts.part(Part.ENGINE).measure(inGauge)
    val trip = parts.part(Part.TRIP).measure(Constraints(minWidth = middle, maxWidth = middle, maxHeight = (room * (if (low) LOW_TRIP_HEIGHT else TRIP_HEIGHT)).roundToInt()))
    val map = parts.part(Part.MAP).measure(Constraints.fixed(middle, room - trip.withGap(gap)))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = (height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        with(top) { place(width, withButtons = !searching) }
        speed.place(0, head)
        speedSmall.place(0, height - small)
        map.place(side + gap, head)
        trip.place(side + gap, height - trip.height)
        // Measured all the same while the search stands there, so the speed's gauge keeps its size.
        if (!searching) {
            engine.place(width - side, head)
            engineSmall.place(width - side, height - small)
        }
        search.place(width - side, 0)
    }
}

/**
 * Says where this is on the screen, whenever that changes. At once: the map and its camera keep clear of these places,
 * and waiting would show them a moment out of place.
 */
internal fun Modifier.onPlaceInRoot(onPlace: (IntRect) -> Unit): Modifier =
    onLayoutRectChanged(throttleMillis = 0, debounceMillis = 0) { onPlace(it.boundsInRoot) }
