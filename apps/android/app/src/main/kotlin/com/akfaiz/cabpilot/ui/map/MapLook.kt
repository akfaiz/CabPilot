package com.akfaiz.cabpilot.ui.map

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import com.akfaiz.cabpilot.core.domain.DashboardStyle
import com.akfaiz.cabpilot.core.presentation.MapRecolor
import com.akfaiz.cabpilot.ui.components.CockpitMagenta
import com.akfaiz.cabpilot.ui.theme.Cab

/**
 * What the map is drawn in: its style, light or dark, with the colors exchanged as [recolor] says (null for its own), and what
 * the app draws on it, the [route] in its [edge] the [truck] with the line around it, and the [rings] ahead of it, null for none.
 */
data class MapLook(val recolor: MapRecolor?, val route: Color, val edge: Color, val truck: Color = route, val truckEdge: Color = Color.White, val rings: Color? = null)

/** That of the dashboard of this [style], or with none of the map itself. The edge of the route is the surface of the cards, so it is never a glare on a dark map. */
@Composable
internal fun mapLook(style: DashboardStyle?): MapLook {
    val route = Cab.colors.accent
    val edge = Cab.colors.card
    return when (style) {
        null -> MapLook(null, route, edge)
        DashboardStyle.MODERN -> MapLook(MapRecolor.MODERN, route, edge)
        DashboardStyle.RETRO -> MapLook(MapRecolor.RETRO, route, edge)
        // A little lighter than the signs, which lie over it, and the truck the other way round to be seen on it.
        DashboardStyle.SIGNS -> MapLook(MapRecolor.SIGNS, SignRoute, edge, truck = Color.White, truckEdge = route)
        DashboardStyle.VFD -> MapLook(MapRecolor.VFD, VfdRoute, Cab.colors.page, truck = Color(0xFFF4FFFC), truckEdge = Cab.colors.page)
        DashboardStyle.COCKPIT -> MapLook(MapRecolor.COCKPIT, CockpitMagenta, Cab.colors.page, truck = Color.Black, truckEdge = Cab.colors.ink, rings = Cab.colors.ink)
    }
}

private val SignRoute = Color(0xFF1467D6)
private val VfdRoute = Color(0xFFFF9F3A)
