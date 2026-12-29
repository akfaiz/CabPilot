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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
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

/** A frame around the map: what it is made of, how wide it is, and the [corner] of the map in it. */
class MapFrame(val brush: Brush, val width: Dp, val corner: Dp = MapCorner)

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

/** Among road signs: the share of the width the plates have beside the map, that of the height the speed's has of both, and how high the row along the bottom is. */
private const val PLATES_WIDTH = 0.365f
private const val SPEED_PLATE = 0.71f
private const val ROW_SHARE = 0.18f
private const val LOW_ROW_SHARE = 0.22f
private val RowMost = 120.dp

/** Signs on a map as wide as this stand on its left, no wider than this or this share of it, and the truck drives beside them; on a narrower one they are as wide as it is. */
private val SignsBeside = 420.dp
private val SignsWidth = 300.dp
private const val SIGNS_SHARE = 0.46f

/**
 * On the VFD dashboard: the map's share of the width, and those of the height of the engine, the speed and the small gauges, one over the other
 * at the left. On a phone on its side the small ones need more of it to be read.
 */
private const val VFD_MAP_WIDTH = 0.372f
private val VfdShares = listOf(0.495f, 0.305f, 0.2f)
private val LowVfdShares = listOf(0.44f, 0.31f, 0.25f)

/** In the cockpit: the shares of the width the two tapes have, how high the tape of the heading is, and how wide what lies on the map at the left is, so that the truck keeps the middle, under its heading. */
private const val SPEED_TAPE = 0.1375f
private const val ENGINE_TAPE = 0.1f
private val HeadingHeight = 30.dp
private val LowHeadingHeight = 24.dp
private val PlatesWidth = 230.dp
private const val PLATES_SHARE = 0.4f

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
 *
 * With [signs] it is laid out for road signs instead ([signsPolicy]): the speed over the engine beside a large map, on which the turn and the arrival
 * stand at the left in every size, and the [trip] with the small gauges in a row along the bottom.
 *
 * With [vfd] ([vfdPolicy]) the map stands over the trip at the right, and all gauges at the left, the small ones together in [speedInstruments].
 *
 * With [cockpit] ([cockpitPolicy]) a large map stands between the two gauges, under the [heading], with the turn and the arrival at its left as among
 * road signs and the [trip] in a row along the bottom. While [centred] the truck keeps the middle of that map.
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
    /** A frame around the map; null for none. */
    mapFrame: MapFrame? = null,
    /** The panel behind everything, as it is from a place in the window on; null where it is the color of the page. */
    panel: ((Offset) -> Brush)? = null,
    /** Drawn as the map where that is not behind this; null where it is. */
    picture: (@Composable () -> Unit)? = null,
    /** What the trip's figures stand on together; null where each stands by itself. */
    tripFace: Modifier? = null,
    /** What there is to show of the road signs; null for a truck's dashboard. */
    signs: LargeMapParts? = null,
    /** What there is to show at the left of the VFD dashboard; null for the others. */
    vfd: VfdParts? = null,
    /** What there is to show around the map of the cockpit dashboard; null for the others. */
    cockpit: LargeMapParts? = null,
    heading: @Composable () -> Unit = {},
    centred: Boolean = false,
) {
    val corner = mapFrame?.corner ?: MapCorner
    val map: @Composable (Modifier) -> Unit = { mapModifier ->
        val page = Cab.colors.page
        var place by remember { mutableStateOf(Offset.Zero) }
        Box(mapModifier.onPlaceInRoot { place = it.topLeft.toOffset(); onMapPlaced(it.toRect()) }) {
            if (picture != null) Box(Modifier.fillMaxSize().clip(RoundedCornerShape(corner))) { picture() }
            // The map's view cannot be clipped to a shape, so what is outside its round corners is painted over.
            Box(
                Modifier.fillMaxSize().drawWithCache {
                    val corners = Path().apply {
                        fillType = PathFillType.EvenOdd
                        addRect(Rect(0f, 0f, size.width, size.height))
                        addRoundRect(RoundRect(0f, 0f, size.width, size.height, CornerRadius(corner.toPx())))
                    }
                    val behind = if (picture == null) panel?.invoke(place) ?: SolidColor(page) else null
                    onDrawBehind {
                        if (behind != null) drawPath(corners, behind)
                        if (mapFrame != null) {
                            val rim = mapFrame.width.toPx()
                            val inner = Size(size.width - rim, size.height - rim)
                            drawRoundRect(mapFrame.brush, Offset(rim / 2, rim / 2), inner, CornerRadius(corner.toPx() - rim / 2), style = Stroke(rim))
                        }
                    }
                },
            )
            val inset = if (mapFrame == null) 8.dp else mapFrame.width + 6.dp
            if (signs != null) {
                CardsAtLeft(inset, SignsWidth, SIGNS_SHARE, onMapCovered, turn, overMapTop, overMapStart, overMapEnd, arrival)
                return@Box
            }
            if (cockpit != null) {
                val head = if (low) LowHeadingHeight else HeadingHeight
                // What tells of a place looked at has buttons, which need more.
                CardsAtLeft(inset, if (centred) PlatesWidth else SignsWidth, if (centred) PLATES_SHARE else SIGNS_SHARE, onMapCovered, turn, overMapTop, overMapStart, overMapEnd, arrival, under = head + 4.dp, centred)
                Box(Modifier.align(Alignment.TopCenter).padding(mapFrame?.width ?: 0.dp).fillMaxWidth().height(head)) { heading() }
                return@Box
            }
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
        val policy = remember(low, instruments, signs, vfd, cockpit, searching, keyboard) {
            when {
                signs != null -> signsPolicy(signs, low, searching, keyboard)
                vfd != null -> vfdPolicy(vfd, low, searching, keyboard)
                cockpit != null -> cockpitPolicy(cockpit, low, searching, keyboard)
                else -> dashboardPolicy(low, instruments, searching, keyboard)
            }
        }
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
                if (signs != null || cockpit != null) Box { trip() } else Column {
                    if (low) arrival()
                    FlowRow(
                        (tripFace ?: Modifier).fillMaxWidth(),
                        horizontalArrangement = if (vfd != null) Arrangement.SpaceBetween else Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                        verticalArrangement = Arrangement.spacedBy(if (tripFace == null) 8.dp else 0.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) { trip() }
                }
            },
            measurePolicy = policy,
        )
    }
}

/** How many pixels of the map's top, bottom and left lie under the cards over it. */
data class MapCover(val top: Int = 0, val bottom: Int = 0, val left: Int = 0)

/** What has something to show around a large map: the [speed], the [engine], and the [row] along the bottom. */
data class LargeMapParts(val speed: Boolean, val engine: Boolean, val row: Boolean)

/** Which parts at the left of the VFD dashboard have something to show, from the top down. */
data class VfdParts(val engine: Boolean, val speed: Boolean, val instruments: Boolean)

/**
 * What lies over a large map, [under] what stands along its top: the [turn] and the [arrival] on its left, no wider than [widest] or this [share] of it, one
 * over the other, and the buttons in the corner across from them. The truck keeps to the part beside them or, [centred], to the middle.
 */
@Composable
private fun CardsAtLeft(
    inset: Dp,
    widest: Dp,
    share: Float,
    onMapCovered: (MapCover) -> Unit,
    turn: @Composable () -> Unit,
    overMapTop: @Composable () -> Unit,
    overMapStart: @Composable () -> Unit,
    overMapEnd: @Composable () -> Unit,
    arrival: @Composable () -> Unit,
    under: Dp = 0.dp,
    centred: Boolean = false,
) {
    BoxWithConstraints(Modifier.fillMaxSize().padding(top = under).padding(inset)) {
        val beside = maxWidth >= SignsBeside
        val density = LocalDensity.current
        val column = if (beside) minOf(widest * density.fontScale, maxWidth * share) else maxWidth
        val insetPx = with(density) { inset.roundToPx() }
        val columnPx = with(density) { column.roundToPx() }
        val underPx = with(density) { under.roundToPx() }
        var top by remember { mutableIntStateOf(0) }
        var bottom by remember { mutableIntStateOf(0) }
        val cover = when {
            beside -> MapCover(top = underPx, left = if (top + bottom > 0 && !centred) columnPx + insetPx else 0)
            else -> MapCover(top = underPx + if (top > 0) top + insetPx else 0, bottom = if (bottom > 0) bottom + insetPx else 0)
        }
        LaunchedEffect(cover) { onMapCovered(cover) }
        Column(Modifier.align(Alignment.TopStart).width(column).onSizeChanged { top = it.height }) {
            turn()
            overMapTop()
        }
        val buttons: @Composable (Modifier, Arrangement.Horizontal) -> Unit = { buttonsModifier, arrangement ->
            Row(buttonsModifier, arrangement, Alignment.Bottom) {
                Box { overMapStart() }
                Box { overMapEnd() }
            }
        }
        if (beside) buttons(Modifier.align(Alignment.BottomEnd), Arrangement.spacedBy(8.dp))
        Column(Modifier.align(Alignment.BottomStart).width(column)) {
            if (!beside) buttons(Modifier.fillMaxWidth(), Arrangement.SpaceBetween)
            Box(Modifier.onSizeChanged { bottom = it.height }) { arrival() }
        }
    }
}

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
 * For road signs: the lamps along the top, the speed over the engine at the left with the map beside them, and the row of the small signs along the
 * bottom. A plate that shows nothing leaves its room to the other one, or to the map. The search takes the right of the map, over the row.
 */
private fun signsPolicy(signs: LargeMapParts, low: Boolean, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val side = side(width, wider = false).coerceAtLeast(0)
    val top = topRow(parts, constraints, side, searching)
    val head = top.height
    val room = (height - head).coerceAtLeast(0)

    val rowHeight = if (signs.row) (room * (if (low) LOW_ROW_SHARE else ROW_SHARE)).roundToInt().coerceAtMost(RowMost.roundToPx()) else 0
    val row = parts.part(Part.TRIP).measure(Constraints.fixed(width, rowHeight))
    val middle = (room - row.withGap(gap)).coerceAtLeast(0)
    val plates = if (signs.speed || signs.engine) (width * PLATES_WIDTH).roundToInt() else 0
    val speedHeight = when {
        !signs.speed -> 0
        !signs.engine -> middle
        else -> ((middle - gap) * SPEED_PLATE).roundToInt().coerceAtLeast(0)
    }
    val engineHeight = if (!signs.engine) 0 else if (!signs.speed) middle else (middle - gap - speedHeight).coerceAtLeast(0)
    val speed = parts.part(Part.SPEED).measure(Constraints.fixed(plates, speedHeight))
    val engine = parts.part(Part.ENGINE).measure(Constraints.fixed(plates, engineHeight))
    val mapFrom = if (plates == 0) 0 else plates + gap
    val map = parts.part(Part.MAP).measure(Constraints.fixed((width - mapFrom - (if (searching) side + gap else 0)).coerceAtLeast(0), middle))
    val searchHeight = minOf(height - keyboard.getBottom(this), height - row.withGap(gap)).coerceAtLeast(0)
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = searchHeight))
    layout(width, height) {
        with(top) { place(width, withButtons = !searching) }
        speed.place(0, head)
        engine.place(0, head + middle - engineHeight)
        map.place(mapFrom, head)
        row.place(0, height - row.height)
        search.place(width - side, 0)
    }
}

/**
 * For the cockpit: the lamps along the top, the map between the tapes of the speed and of the engine, and the row along the bottom. What shows nothing leaves
 * its room to the map. The search takes the right side, over the row, and what was there moves beside it.
 */
private fun cockpitPolicy(cockpit: LargeMapParts, low: Boolean, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val side = side(width, wider = false).coerceAtLeast(0)
    val top = topRow(parts, constraints, side, searching)
    val head = top.height
    val room = (height - head).coerceAtLeast(0)

    val rowHeight = if (cockpit.row) (room * (if (low) LOW_ROW_SHARE else ROW_SHARE)).roundToInt().coerceAtMost(RowMost.roundToPx()) else 0
    val row = parts.part(Part.TRIP).measure(Constraints.fixed(width, rowHeight))
    val middle = (room - row.withGap(gap)).coerceAtLeast(0)
    val free = (width - if (searching) side + gap else 0).coerceAtLeast(0)
    val speedWidth = if (cockpit.speed) (width * SPEED_TAPE).roundToInt() else 0
    val engineWidth = if (cockpit.engine) (width * ENGINE_TAPE).roundToInt() else 0
    val mapFrom = if (speedWidth == 0) 0 else speedWidth + gap
    val mapTo = if (engineWidth == 0) free else free - engineWidth - gap
    val speed = parts.part(Part.SPEED).measure(Constraints.fixed(speedWidth, middle))
    val engine = parts.part(Part.ENGINE).measure(Constraints.fixed(engineWidth, middle))
    val map = parts.part(Part.MAP).measure(Constraints.fixed((mapTo - mapFrom).coerceAtLeast(0), middle))
    val searchHeight = minOf(height - keyboard.getBottom(this), height - row.withGap(gap)).coerceAtLeast(0)
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = searchHeight))
    layout(width, height) {
        with(top) { place(width, withButtons = !searching) }
        speed.place(0, head)
        map.place(mapFrom, head)
        engine.place(free - engineWidth, head)
        row.place(0, height - row.height)
        search.place(width - side, 0)
    }
}

/**
 * For the VFD dashboard: the lamps along the top, at the left the engine over the speed over the small gauges, and at the right the map over the trip.
 * What shows nothing leaves its room to the others at the left or, where none does, to the map. The search takes the right side, and what was there moves beside it.
 */
private fun vfdPolicy(vfd: VfdParts, low: Boolean, searching: Boolean, keyboard: WindowInsets) = MeasurePolicy { parts, constraints ->
    val gap = Gap.roundToPx()
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val side = side(width, wider = false).coerceAtLeast(0)
    val top = topRow(parts, constraints, side, searching)
    val head = top.height
    val room = (height - head).coerceAtLeast(0)

    val free = (width - if (searching) side + gap else 0).coerceAtLeast(0)
    val shares = (if (low) LowVfdShares else VfdShares).zip(listOf(vfd.engine, vfd.speed, vfd.instruments)) { share, shown -> if (shown) share else 0f }
    val gauges = shares.sum()
    val right = when {
        gauges == 0f -> free
        low || searching -> middle(width, wider = !searching)
        else -> maxOf((width * VFD_MAP_WIDTH).roundToInt(), MapNarrowest.roundToPx()).coerceAtMost(width / 2)
    }
    val left = if (gauges == 0f) 0 else (free - right - gap).coerceAtLeast(0)
    val heights = shares.map { if (gauges == 0f) 0 else (room * it / gauges).toInt() }
    val columns = listOf(Part.ENGINE, Part.SPEED, Part.SPEED_INSTRUMENTS).zip(heights) { part, high -> parts.part(part).measure(Constraints.fixed(left, high)) }
    val trip = parts.part(Part.TRIP).measure(Constraints(minWidth = right, maxWidth = right, maxHeight = (room * (if (low) LOW_TRIP_HEIGHT else TRIP_HEIGHT)).roundToInt()))
    val map = parts.part(Part.MAP).measure(Constraints.fixed(right, (room - trip.withGap(gap)).coerceAtLeast(0)))
    val search = parts.part(Part.SEARCH).measure(Constraints(maxWidth = side, maxHeight = (height - keyboard.getBottom(this)).coerceAtLeast(0)))
    layout(width, height) {
        with(top) { place(width, withButtons = !searching) }
        var y = head
        for (part in columns) {
            part.place(0, y)
            y += part.height
        }
        map.place(free - right, head)
        trip.place(free - right, height - trip.height)
        search.place(width - side, 0)
    }
}

/**
 * Says where this is on the screen, whenever that changes. At once: the map and its camera keep clear of these places,
 * and waiting would show them a moment out of place.
 */
internal fun Modifier.onPlaceInRoot(onPlace: (IntRect) -> Unit): Modifier =
    onLayoutRectChanged(throttleMillis = 0, debounceMillis = 0) { onPlace(it.boundsInRoot) }
