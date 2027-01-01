package com.akfaiz.cabpilot.ui.map

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.LonLat
import com.akfaiz.cabpilot.core.presentation.RangeRing
import com.akfaiz.cabpilot.core.presentation.RangeRings
import com.akfaiz.cabpilot.core.presentation.VectorStyle
import kotlin.math.roundToInt
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.LineString
import org.maplibre.geojson.Point

// The names of the app's own sources, layers and image in the style.
private const val TRUCK_IMAGE = "truck-arrow"
private const val TRUCK_SOURCE = "truck"
private const val TRUCK_LAYER = "truck-layer"
private const val ROUTE_SOURCE = "route"
private const val ROUTE_CASING_LAYER = "route-casing"
private const val ROUTE_LAYER = "route-line"
private const val RINGS_SOURCE = "rings"
private const val RINGS_LAYER = "rings-arcs"
private const val RINGS_NAMES_LAYER = "rings-names"

/** What a ring's place on the map says. */
private const val RING_WORDS = "words"
private const val DESTINATION_SOURCE = "destination"
private const val DESTINATION_LAYER = "destination-pin"
private const val STOPS_SOURCE = "stops"
private const val STOPS_LAYER = "stops-pins"
private const val PREVIEW_SOURCE = "preview"
private const val PREVIEW_LAYER = "preview-pin"

/** What the app draws on the map itself: the [route] with the truck and the place looked at, their [edge], the [destination] with the stops, and the [rings] ahead of the truck, null for none. */
internal class OwnColors(val route: Int, val edge: Int, val destination: Int, val truck: Int, val truckEdge: Int, val rings: Int?)

/** Where the app's own layers take what they draw from. */
internal class OwnSources(
    val truck: GeoJsonSource,
    val route: GeoJsonSource,
    val destination: GeoJsonSource,
    val stops: GeoJsonSource,
    val preview: GeoJsonSource,
    val rings: GeoJsonSource?,
)

/** How wide the truck's arrow is: less on a phone, where the same arrow takes much more of the map than on a tablet. */
@Composable
internal fun truckArrowWidth(): Dp = if (LocalConfiguration.current.smallestScreenWidthDp < TABLET_WIDTH_DP) 32.dp else 38.dp

private const val TABLET_WIDTH_DP = 600

/** Adds the app's own layers to a style that has just loaded, with nothing on them yet. */
internal fun Style.addOwnLayers(colors: OwnColors, arrowWidthPx: Float): OwnSources {
    addImage(TRUCK_IMAGE, truckArrow(colors.truck, colors.truckEdge, arrowWidthPx))
    // The route goes over the roads and under the map's icons and names, so a traffic light on it is seen; its
    // destination goes over those, under the truck.
    val line = GeoJsonSource(ROUTE_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    val pin = GeoJsonSource(DESTINATION_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    val stops = GeoJsonSource(STOPS_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    val preview = GeoJsonSource(PREVIEW_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    addSource(line)
    addSource(pin)
    addSource(stops)
    addSource(preview)
    addLayerBelow(
        LineLayer(ROUTE_CASING_LAYER, ROUTE_SOURCE).withProperties(
            PropertyFactory.lineColor(colors.edge),
            PropertyFactory.lineWidth(byZoom(5f, 13f)),
            PropertyFactory.lineCap("round"),
            PropertyFactory.lineJoin("round"),
        ),
        VectorStyle.FIRST_ICON_LAYER,
    )
    addLayerBelow(
        LineLayer(ROUTE_LAYER, ROUTE_SOURCE).withProperties(
            PropertyFactory.lineColor(colors.route),
            PropertyFactory.lineWidth(byZoom(3f, 9f)),
            PropertyFactory.lineCap("round"),
            PropertyFactory.lineJoin("round"),
        ),
        VectorStyle.FIRST_ICON_LAYER,
    )
    val rings = colors.rings?.let { addRings(it) }
    addLayer(
        CircleLayer(DESTINATION_LAYER, DESTINATION_SOURCE).withProperties(
            PropertyFactory.circleRadius(byZoom(5f, 9f)),
            PropertyFactory.circleColor(colors.destination),
            PropertyFactory.circleStrokeColor(colors.edge),
            PropertyFactory.circleStrokeWidth(byZoom(2f, 4f)),
        ),
    )
    // The stops on the way: rings in the color of the destination, which is filled.
    addLayer(
        CircleLayer(STOPS_LAYER, STOPS_SOURCE).withProperties(
            PropertyFactory.circleRadius(byZoom(4f, 7f)),
            PropertyFactory.circleColor(colors.edge),
            PropertyFactory.circleStrokeColor(colors.destination),
            PropertyFactory.circleStrokeWidth(byZoom(3f, 5f)),
        ),
    )
    // The place being looked at, over the destination and under the truck.
    addLayer(
        CircleLayer(PREVIEW_LAYER, PREVIEW_SOURCE).withProperties(
            PropertyFactory.circleRadius(byZoom(6f, 10f)),
            PropertyFactory.circleColor(colors.route),
            PropertyFactory.circleStrokeColor(colors.edge),
            PropertyFactory.circleStrokeWidth(byZoom(2f, 4f)),
        ),
    )
    val source = GeoJsonSource(TRUCK_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    addSource(source)
    addLayer(
        SymbolLayer(TRUCK_LAYER, TRUCK_SOURCE).withProperties(
            PropertyFactory.iconImage(TRUCK_IMAGE),
            // Smaller from afar, where a full-size arrow would cover a country.
            PropertyFactory.iconSize(byZoom(0.55f, 1f)),
            PropertyFactory.iconRotate(Expression.get("bearing")),
            PropertyFactory.iconRotationAlignment("map"),
            PropertyFactory.iconAllowOverlap(true),
            PropertyFactory.iconIgnorePlacement(true),
        ),
    )
    return OwnSources(truck = source, route = line, destination = pin, stops = stops, preview = preview, rings = rings)
}

/** The rings ahead of the truck, dashed, over the route and under the map's icons and names. */
private fun Style.addRings(color: Int): GeoJsonSource {
    val source = GeoJsonSource(RINGS_SOURCE, FeatureCollection.fromFeatures(emptyList()))
    addSource(source)
    addLayerBelow(
        LineLayer(RINGS_LAYER, RINGS_SOURCE).withProperties(
            PropertyFactory.lineColor(color),
            PropertyFactory.lineOpacity(0.55f),
            PropertyFactory.lineWidth(1.5f),
            PropertyFactory.lineDasharray(arrayOf(4f, 4.5f)),
        ),
        VectorStyle.FIRST_ICON_LAYER,
    )
    addLayer(
        SymbolLayer(RINGS_NAMES_LAYER, RINGS_SOURCE).withFilter(Expression.has(RING_WORDS)).withProperties(
            PropertyFactory.textField(Expression.get(RING_WORDS)),
            PropertyFactory.textFont(arrayOf(VectorStyle.FONT)),
            PropertyFactory.textSize(11f),
            PropertyFactory.textColor(color),
            PropertyFactory.textOpacity(0.7f),
            PropertyFactory.textAnchor("left"),
            PropertyFactory.textOffset(arrayOf(0.5f, 0f)),
            PropertyFactory.textAllowOverlap(true),
            PropertyFactory.textIgnorePlacement(true),
        ),
    )
    return source
}

/** Draws [rings] ahead of the [truck], each with its distance. */
internal fun GeoJsonSource.showRings(truck: LiveMarker, rings: List<RangeRing>) {
    fun point(at: LonLat) = Point.fromLngLat(at.lon, at.lat)
    setGeoJson(
        FeatureCollection.fromFeatures(
            rings.flatMap { ring ->
                listOf(
                    Feature.fromGeometry(LineString.fromLngLats(RangeRings.arc(truck, ring.radiusM).map(::point))),
                    Feature.fromGeometry(point(RangeRings.label(truck, ring.radiusM))).also { it.addStringProperty(RING_WORDS, ring.words) },
                )
            },
        ),
    )
}

/** Draws [places] on this source, instead of what was there. */
internal fun GeoJsonSource.showPoints(places: List<LonLat>) =
    setGeoJson(FeatureCollection.fromFeatures(places.map { Feature.fromGeometry(Point.fromLngLat(it.lon, it.lat)) }))

internal fun GeoJsonSource.clear() = setGeoJson(FeatureCollection.fromFeatures(emptyList()))

/** [far] up to zoom 8, growing to [near] from zoom 13 on. */
private fun byZoom(far: Float, near: Float): Expression =
    Expression.interpolate(Expression.linear(), Expression.zoom(), Expression.stop(8, far), Expression.stop(13, near))

/** A truck arrow pointing north (up); the symbol layer rotates it by the bearing. */
private fun truckArrow(color: Int, edge: Int, widthPx: Float): Bitmap {
    // The arrow is two thirds as wide as its square, which leaves room for the edge.
    val size = (widthPx * 1.5f).roundToInt()
    val unit = size / 96f
    val bitmap = createBitmap(size, size)
    val canvas = Canvas(bitmap)
    val path = Path().apply {
        moveTo(size / 2f, 6 * unit)
        lineTo(size - 16 * unit, size - 8 * unit)
        lineTo(size / 2f, size * 0.72f)
        lineTo(16 * unit, size - 8 * unit)
        close()
    }
    canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = color })
    canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = edge; style = Paint.Style.STROKE; strokeWidth = 5 * unit })
    return bitmap
}
