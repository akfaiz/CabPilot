package com.akfaiz.cabpilot.ui.map

import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.toColorInt
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme

/** Some colors of a map style, as its file has them. */
private class StyleColors(val land: String, val water: String, val casing: String, val road: String)

/** Those of `light.json` and `dark.json`. */
private val LightStyle = StyleColors(land = "#e9efe1", water = "#c9dfee", casing = "#90a2ae", road = "#ffffff")
private val DarkStyle = StyleColors(land = "#192d29", water = "#0a1621", casing = "#5c768e", road = "#3a5066")

/**
 * A made-up piece of map with the truck on its route, for a picture of the driving screen: in the colors of the real one,
 * with the [look] of that, but with no map package behind it. The truck stands [truckAt] this share of the height and [across] this of the width.
 */
@Composable
internal fun MapPicture(look: MapLook, truckAt: Float, modifier: Modifier = Modifier, across: Float = 0.5f) {
    val recolor = look.recolor
    val style = if (LocalDarkTheme.current) DarkStyle else LightStyle
    fun color(of: String, ofLine: Boolean = false) = Color((recolor?.of(of, ofLine) ?: of).toColorInt())
    val land = color(style.land)
    val water = color(style.water)
    val casing = color(style.casing)
    val largeCasing = color(style.casing, ofLine = true)
    val small = color(style.road)
    val large = color(style.road, ofLine = true)
    val route = look.route
    val routeEdge = look.edge
    val arrowWidth = truckArrowWidth()
    Spacer(
        modifier.drawWithCache {
            val truck = Offset(size.width * across, size.height * truckAt)
            // The turn is up the road from the truck, wherever that stands.
            val turn = Offset(truck.x, truck.y * 0.45f)
            val lake = lake(size)
            val streets = streets(size, truck, turn)
            val roads = roads(size, turn)
            val way = way(size, truck, turn)
            val arrow = truckArrow(truck, arrowWidth.toPx())
            fun line(width: Dp) = Stroke(width.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
            val lines = listOf(
                Triple(streets, casing, line(9.dp)), Triple(streets, small, line(7.dp)),
                Triple(roads, largeCasing, line(18.dp)), Triple(roads, large, line(15.dp)),
                Triple(way, routeEdge, line(13.dp)), Triple(way, route, line(9.dp)),
            )
            val rim = line(2.5.dp)
            val dashes = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(7.dp.toPx(), 8.dp.toPx())))
            onDrawBehind {
                drawRect(land)
                drawPath(lake, water)
                for ((path, ink, stroke) in lines) drawPath(path, ink, style = stroke)
                if (look.rings != null) for (share in listOf(0.3f, 0.62f)) {
                    val radius = truck.y * share
                    drawArc(look.rings, -158f, 136f, useCenter = false, truck - Offset(radius, radius), Size(radius * 2, radius * 2), alpha = 0.5f, style = dashes)
                }
                drawPath(arrow, look.truck)
                drawPath(arrow, look.truckEdge, style = rim)
            }
        },
    )
}

/** Water that comes in from the left. */
private fun lake(size: Size) = Path().apply {
    val w = size.width
    val h = size.height
    moveTo(0f, h * 0.3f)
    cubicTo(w * 0.16f, h * 0.28f, w * 0.12f, h * 0.44f, w * 0.26f, h * 0.48f)
    cubicTo(w * 0.38f, h * 0.52f, w * 0.3f, h * 0.68f, w * 0.18f, h * 0.7f)
    cubicTo(w * 0.1f, h * 0.72f, w * 0.08f, h * 0.84f, 0f, h * 0.84f)
    close()
}

/** The small streets, which lead to the large roads. */
private fun streets(size: Size, truck: Offset, turn: Offset) = Path().apply {
    val w = size.width
    val h = size.height
    val between = (truck.y + turn.y) / 2
    moveTo(truck.x, between)
    cubicTo(w * 0.64f, between, w * 0.66f, h * 0.62f, w, h * 0.6f)
    moveTo(w * 0.76f, turn.y)
    cubicTo(w * 0.74f, h * 0.45f, w * 0.84f, h * 0.75f, w * 0.78f, h)
    moveTo(w * 0.32f, 0f)
    cubicTo(w * 0.3f, turn.y * 0.6f, w * 0.38f, turn.y, w * 0.36f, turn.y * 1.1f)
    moveTo(truck.x, h * 0.86f)
    lineTo(w * 0.26f, h)
}

/** The road the truck is on and the one that crosses it. */
private fun roads(size: Size, turn: Offset) = Path().apply {
    val w = size.width
    val h = size.height
    moveTo(turn.x, h)
    lineTo(turn.x, turn.y)
    cubicTo(turn.x, turn.y * 0.6f, w * 0.44f, turn.y * 0.4f, w * 0.44f, 0f)
    moveTo(0f, turn.y * 1.2f)
    cubicTo(w * 0.2f, turn.y * 1.25f, w * 0.35f, turn.y, turn.x, turn.y)
    onward(w, turn)
}

/** What is left of the route: from the truck to the turn, and to the right from there. */
private fun way(size: Size, truck: Offset, turn: Offset) = Path().apply {
    moveTo(truck.x, truck.y)
    lineTo(turn.x, turn.y)
    onward(size.width, turn)
}

/** The road on the right of the [turn], which the route takes. */
private fun Path.onward(width: Float, turn: Offset) =
    cubicTo(width * 0.66f, turn.y, width * 0.8f, turn.y * 1.1f, width, turn.y * 0.5f)

/** The arrow the map marks the truck with, pointing up. */
private fun truckArrow(at: Offset, width: Float) = Path().apply {
    val half = width / 2
    moveTo(at.x, at.y - half * 1.25f)
    lineTo(at.x + half, at.y + half * 1.2f)
    lineTo(at.x, at.y + half * 0.7f)
    lineTo(at.x - half, at.y + half * 1.2f)
    close()
}
