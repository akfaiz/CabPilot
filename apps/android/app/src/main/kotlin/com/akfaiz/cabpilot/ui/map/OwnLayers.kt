package com.akfaiz.cabpilot.ui.map

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.core.graphics.createBitmap
import com.akfaiz.cabpilot.core.domain.LonLat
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
import org.maplibre.geojson.Point

// The names of the app's own sources, layers and image in the style.
private const val TRUCK_IMAGE = "truck-arrow"
private const val TRUCK_SOURCE = "truck"
private const val TRUCK_LAYER = "truck-layer"
private const val ROUTE_SOURCE = "route"
private const val ROUTE_CASING_LAYER = "route-casing"
private const val ROUTE_LAYER = "route-line"
private const val DESTINATION_SOURCE = "destination"
private const val DESTINATION_LAYER = "destination-pin"
private const val STOPS_SOURCE = "stops"
private const val STOPS_LAYER = "stops-pins"
private const val PREVIEW_SOURCE = "preview"
private const val PREVIEW_LAYER = "preview-pin"

/** What the app draws on the map itself: the [route] with the truck and the place looked at, their [edge], and the [destination] with the stops. */
internal class OwnColors(val route: Int, val edge: Int, val destination: Int, val truck: Int, val truckEdge: Int)

/** Where the app's own layers take what they draw from. */
internal class OwnSources(
    val truck: GeoJsonSource,
    val route: GeoJsonSource,
    val destination: GeoJsonSource,
    val stops: GeoJsonSource,
    val preview: GeoJsonSource,
)

/** Adds the app's own layers to a style that has just loaded, with nothing on them yet. */
internal fun Style.addOwnLayers(colors: OwnColors, density: Float): OwnSources {
    addImage(TRUCK_IMAGE, truckArrow(colors.truck, colors.truckEdge, density))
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
    return OwnSources(truck = source, route = line, destination = pin, stops = stops, preview = preview)
}

/** Draws [places] on this source, instead of what was there. */
internal fun GeoJsonSource.showPoints(places: List<LonLat>) =
    setGeoJson(FeatureCollection.fromFeatures(places.map { Feature.fromGeometry(Point.fromLngLat(it.lon, it.lat)) }))

internal fun GeoJsonSource.clear() = setGeoJson(FeatureCollection.fromFeatures(emptyList()))

/** [far] up to zoom 8, growing to [near] from zoom 13 on. */
private fun byZoom(far: Float, near: Float): Expression =
    Expression.interpolate(Expression.linear(), Expression.zoom(), Expression.stop(8, far), Expression.stop(13, near))

/** A truck arrow pointing north (up); the symbol layer rotates it by the bearing. */
private fun truckArrow(color: Int, edge: Int, density: Float): Bitmap {
    // In dp, so it is as large on a dense screen as on any other: the arrow shows about 44 by 56 dp.
    val size = (66 * density).roundToInt()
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
