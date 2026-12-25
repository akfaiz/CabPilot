package com.akfaiz.cabpilot.ui.map

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.util.Log
import android.view.View
import androidx.compose.foundation.layout.fillMaxSize
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.domain.LonLatBounds
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.MapRecolor
import com.akfaiz.cabpilot.core.presentation.RouteLine
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.uiText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.graphics.createBitmap
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.presentation.VectorStyle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.suspendCancellableCoroutine
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.Property
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.LineString
import org.maplibre.geojson.Point
import kotlin.coroutines.resume
import kotlin.math.roundToInt

/** What the driver is not shown. The rule against [Log] is for apps with Timber, which this one does not have. */
@SuppressLint("LogNotTimber")
private fun logProblem(error: Exception) {
    Log.w("CabPilotMap", error)
}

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

/** A place looked at before leading to it comes into view at least this close. */
private const val PREVIEW_ZOOM = 12.5

/** The camera flies to a place looked at over this long, so a jump across the map reads as a movement. */
private const val PREVIEW_FLIGHT_MS = 900

/** Of the map left clear of the dials at the bottom, how much is kept above a place looked at, for the popup over its pin. */
private const val PREVIEW_HEADROOM = 0.4
/**
 * How far the camera tilts while the map turns with the truck, and how much of the map left clear of the dials below it
 * is kept above the truck: the truck sits in the lower part of what shows, for the road ahead.
 */
private const val FOLLOW_TILT = 45.0
private const val LOOK_AHEAD = 0.4

/** The camera glides to each new position of the truck instead of jumping, so the road ahead moves smoothly. */
private const val FOLLOW_GLIDE_MS = 280

/** How much of the screen is left clear around the whole package: more below, where the dials are. */
private const val OVERVIEW_SIDE = 0.02
private const val OVERVIEW_TOP = 0.05
private const val OVERVIEW_BOTTOM = 0.18

/**
 * Zoom levels the first view without a truck is closer than the game's part of the package: that reaches far past the
 * roads, so a fit of all of it leaves them small.
 */
private const val FIRST_LOOK_ZOOM_IN = 1.0

/**
 * A place to fly to and mark with a pin. A new [tick] flies again, also to a place the camera was already sent to.
 * [rightInsetPx] and [bottomInsetPx] are how much of the right and bottom edges of the map is covered, so the pin
 * lands in what is left. It lands at least [highestPx] down the map, where its popup needs that much over it.
 */
data class MapFocus(val tick: Int, val lon: Double, val lat: Double, val rightInsetPx: Int = 0, val bottomInsetPx: Int = 0, val highestPx: Int = 0)

private fun LonLatBounds.toCamera(): LatLngBounds =
    LatLngBounds.Builder().include(LatLng(south, west)).include(LatLng(north, east)).build()

/** [far] up to zoom 8, growing to [near] from zoom 13 on. */
private fun byZoom(far: Float, near: Float): Expression =
    Expression.interpolate(Expression.linear(), Expression.zoom(), Expression.stop(8, far), Expression.stop(13, near))

/** Drives a [MapView]'s lifecycle from a Compose lifecycle, never calling a step twice or out of order. */
private class MapViewDriver(private val view: MapView) {
    private var level = 0 // 0 none, 1 created, 2 started, 3 resumed

    fun moveTo(target: Int) {
        while (level < target) {
            when (level) {
                0 -> view.onCreate(null)
                1 -> view.onStart()
                else -> view.onResume()
            }
            level++
        }
        while (level > target) {
            when (level) {
                3 -> view.onPause()
                2 -> view.onStop()
                else -> view.onDestroy()
            }
            level--
        }
    }
}

/**
 * The vector map: MapLibre Native drawing a verified local package with an APK style. It only draws:
 * the screen around it decides what the controls look like and owns [following] and [headingUp]. While
 * following, the camera keeps the truck in view (a little below the middle when the map turns with it, as a
 * navigation app does); a finger on the map ends following through [onFollowingChange]. The [marker] arrives
 * already through the identity and freshness gate (`VectorManifest.liveMarker`): no pose, no marker.
 */
@Composable
fun VectorMapView(
    pkg: VectorPackage,
    marker: LiveMarker?,
    following: Boolean,
    onFollowingChange: (Boolean) -> Unit,
    headingUp: Boolean,
    /** Grows each time the map is asked to turn back to north, where it is and as close as it is. */
    northRequest: Int,
    onProblem: (UiText) -> Unit,
    modifier: Modifier = Modifier,
    /**
     * The CabPilot route to draw (already through the identity gate, `routeOnMap`), or null. Another instance is drawn
     * anew, so the caller keeps it for as long as the route is the same.
     */
    route: RouteLine? = null,
    /** A press and hold on the map, at this synthetic longitude and latitude. */
    onLongPress: (lon: Double, lat: Double) -> Unit = { _, _ -> },
    /** A tap on the map itself. */
    onMapClick: () -> Unit = {},
    /** The place being looked at: marked with a pin, and the camera flies to it each time it is a new one. Null for none. */
    focus: MapFocus? = null,
    /** Where the pin of [focus] is on the view, in pixels, each time it or the camera moves; null while there is none. */
    onFocusScreen: (Offset?) -> Unit = {},
    /** The camera's bearing, degrees clockwise from north, each time it moves. */
    onBearingChange: (Float) -> Unit = {},
    /** How close the camera follows ([Display.followZoom]); a finger that changes the zoom ends following. */
    followZoom: Double = Display.STREET_ZOOM,
    /** Whether the dashed secret roads are drawn; changing it takes effect at once, without loading the style again. */
    showSecretRoads: Boolean = true,
    /** Whether traffic lights are marked; it takes effect as [showSecretRoads] does. */
    showTrafficLights: Boolean = true,
    /** Other colors for the style's template, as the retro dashboard has; null for the template's own. */
    recolor: MapRecolor? = null,
    /** How much of the bottom of the view is covered under the truck; it is kept above that. */
    bottomInsetPx: Int = 0,
    /** How much of the top of the view is covered by cards over its middle; the truck is kept below them. */
    topInsetPx: Int = 0,
    /** How much of the right of the view a panel covers; the truck is kept in the middle of the rest. */
    rightInsetPx: Int = 0,
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val manifest = pkg.manifest
    // The map follows the app's own theme (its setting, not the device's), so it never clashes with the screen around it.
    val dark = LocalDarkTheme.current
    val truckColor = Cab.colors.accent.toArgb()
    val density = LocalDensity.current.density
    val currentFollowingChange by rememberUpdatedState(onFollowingChange)
    val currentProblem by rememberUpdatedState(onProblem)
    val currentLongPress by rememberUpdatedState(onLongPress)
    val currentMapClick by rememberUpdatedState(onMapClick)
    val currentFocus by rememberUpdatedState(focus)
    val currentFocusScreen by rememberUpdatedState(onFocusScreen)
    val currentBearingChange by rememberUpdatedState(onBearingChange)
    val routeColor = Cab.colors.accent.toArgb()
    val pinColor = Cab.colors.danger.toArgb()
    val previewColor = Cab.colors.accent.toArgb()
    // The edge of the route is the page's own surface: white on the light map, deep navy on the dark one, never a glare.
    val routeEdge = Cab.colors.card.toArgb()

    val mapView = remember(pkg) {
        MapLibre.getInstance(context.applicationContext)
        // The focus goes to the map when a text field gives it up: Android would shade the whole map for that.
        MapView(context).apply { defaultFocusHighlightEnabled = false }
    }
    DisposableEffect(mapView, lifecycle) {
        val driver = MapViewDriver(mapView)
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_CREATE -> driver.moveTo(1)
                Lifecycle.Event.ON_START -> driver.moveTo(2)
                Lifecycle.Event.ON_RESUME -> driver.moveTo(3)
                Lifecycle.Event.ON_PAUSE -> driver.moveTo(2)
                Lifecycle.Event.ON_STOP -> driver.moveTo(1)
                Lifecycle.Event.ON_DESTROY -> driver.moveTo(0)
                else -> Unit
            }
        }
        lifecycle.addObserver(observer) // replays the events up to the current state
        onDispose {
            lifecycle.removeObserver(observer)
            driver.moveTo(0)
        }
    }

    var map by remember(mapView) { mutableStateOf<MapLibreMap?>(null) }
    var styleVersion by remember(mapView) { mutableIntStateOf(0) }
    var truckSource by remember(mapView) { mutableStateOf<GeoJsonSource?>(null) }
    var routeSource by remember(mapView) { mutableStateOf<GeoJsonSource?>(null) }
    var destinationSource by remember(mapView) { mutableStateOf<GeoJsonSource?>(null) }
    var stopsSource by remember(mapView) { mutableStateOf<GeoJsonSource?>(null) }
    var previewSource by remember(mapView) { mutableStateOf<GeoJsonSource?>(null) }
    var placedCamera by remember(mapView) { mutableStateOf(false) }
    var followed by remember(mapView) { mutableStateOf(false) }
    // A view made larger or smaller places the truck again, also one that stands still.
    var viewSize by remember(mapView) { mutableStateOf(IntSize.Zero) }
    // Where the camera last rested (latitude, longitude, zoom, bearing, tilt), for the new view after the screen is
    // made again, as on a theme or language change.
    var restingCamera by rememberSaveable(manifest.sha256) { mutableStateOf<DoubleArray?>(null) }

    LaunchedEffect(mapView) {
        try {
            val ready = suspendCancellableCoroutine { continuation -> mapView.getMapAsync { continuation.resume(it) } }
            ready.setMinZoomPreference(manifest.tiles.minZoom.toDouble())
            ready.setMaxZoomPreference(manifest.tiles.maxZoom + 4.0)
            ready.uiSettings.isTiltGesturesEnabled = false
            ready.uiSettings.isCompassEnabled = false
            ready.uiSettings.isAttributionEnabled = false
            ready.uiSettings.isLogoEnabled = false
            // A finger on the map ends following; the Recenter button starts it again.
            ready.addOnCameraMoveStartedListener { reason ->
                if (reason == MapLibreMap.OnCameraMoveStartedListener.REASON_API_GESTURE) currentFollowingChange(false)
            }
            val report = {
                currentBearingChange(ready.cameraPosition.bearing.toFloat())
                val at = currentFocus?.let { ready.projection.toScreenLocation(LatLng(it.lat, it.lon)) }
                currentFocusScreen(at?.let { Offset(it.x, it.y) })
            }
            ready.addOnCameraMoveListener { report() }
            ready.addOnCameraIdleListener {
                report()
                // Until it has been placed, the camera is only where a new view starts.
                if (!placedCamera) return@addOnCameraIdleListener
                val at = ready.cameraPosition
                at.target?.let { restingCamera = doubleArrayOf(it.latitude, it.longitude, at.zoom, at.bearing, at.tilt) }
            }
            report()
            ready.addOnMapLongClickListener { at ->
                currentLongPress(at.longitude, at.latitude)
                true
            }
            ready.addOnMapClickListener {
                currentMapClick()
                false
            }
            map = ready
        } catch (e: CancellationException) { throw e }
        catch (e: Exception) {
            logProblem(e)
            currentProblem(uiText(R.string.map_cannot_start))
        }
    }

    // Zoomed all the way out, the whole package fills the screen and no further: not a stamp in an empty page. The
    // middle of the screen stays on the package too, so it cannot be dragged out of sight. Again on each new size.
    DisposableEffect(map, mapView, pkg) {
        val ready = map ?: return@DisposableEffect onDispose {}
        val bounds = manifest.projection.lonLatBounds().toCamera()
        ready.setLatLngBoundsForCameraTarget(bounds)
        fun limit(width: Int, height: Int) {
            if (width == 0 || height == 0) return
            // The fit is asked for with the old limit out of the way, or the old one would answer.
            ready.setMinZoomPreference(manifest.tiles.minZoom.toDouble())
            val side = (width * OVERVIEW_SIDE).toInt()
            val padding = intArrayOf(side, (height * OVERVIEW_TOP).toInt(), side, (height * OVERVIEW_BOTTOM).toInt())
            val fit = ready.getCameraForLatLngBounds(bounds, padding, 0.0, 0.0) ?: return
            ready.setMinZoomPreference(fit.zoom.coerceIn(manifest.tiles.minZoom.toDouble(), Display.STREET_ZOOM))
        }
        val listener = View.OnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            if (right - left != oldRight - oldLeft || bottom - top != oldBottom - oldTop) limit(right - left, bottom - top)
        }
        mapView.addOnLayoutChangeListener(listener)
        limit(mapView.width, mapView.height)
        onDispose { mapView.removeOnLayoutChangeListener(listener) }
    }

    // The style, again whenever the light or dark theme changes. The truck layer lives in the style, so it is added each time.
    LaunchedEffect(map, pkg, dark, recolor) {
        val ready = map ?: return@LaunchedEffect
        try {
            // Read and built off the main thread, which has the dials to draw.
            val (json, logos) = withContext(Dispatchers.IO) {
                val template = context.assets.open("styles/${if (dark) "dark" else "light"}.json").bufferedReader().use { it.readText() }
                VectorStyle.build(template, pkg.file.absolutePath).let { recolor?.apply(it) ?: it } to CompanyLogos.load(pkg.file)
            }
            truckSource = null
            routeSource = null
            destinationSource = null
            stopsSource = null
            previewSource = null
            ready.setStyle(Style.Builder().fromJson(json)) { style ->
                style.addImage(TRUCK_IMAGE, truckArrow(truckColor, density))
                for ((name, bitmap) in logos) style.addImage(name, bitmap)
                // The route goes over the roads and under the map's icons and names, so a traffic light on it is seen; its
                // destination goes over those, under the truck.
                val line = GeoJsonSource(ROUTE_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                val pin = GeoJsonSource(DESTINATION_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                val stops = GeoJsonSource(STOPS_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                val preview = GeoJsonSource(PREVIEW_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                style.addSource(line)
                style.addSource(pin)
                style.addSource(stops)
                style.addSource(preview)
                style.addLayerBelow(
                    LineLayer(ROUTE_CASING_LAYER, ROUTE_SOURCE).withProperties(
                        PropertyFactory.lineColor(routeEdge),
                        PropertyFactory.lineWidth(byZoom(5f, 13f)),
                        PropertyFactory.lineCap("round"),
                        PropertyFactory.lineJoin("round"),
                    ),
                    VectorStyle.FIRST_ICON_LAYER,
                )
                style.addLayerBelow(
                    LineLayer(ROUTE_LAYER, ROUTE_SOURCE).withProperties(
                        PropertyFactory.lineColor(routeColor),
                        PropertyFactory.lineWidth(byZoom(3f, 9f)),
                        PropertyFactory.lineCap("round"),
                        PropertyFactory.lineJoin("round"),
                    ),
                    VectorStyle.FIRST_ICON_LAYER,
                )
                style.addLayer(
                    CircleLayer(DESTINATION_LAYER, DESTINATION_SOURCE).withProperties(
                        PropertyFactory.circleRadius(byZoom(5f, 9f)),
                        PropertyFactory.circleColor(pinColor),
                        PropertyFactory.circleStrokeColor(routeEdge),
                        PropertyFactory.circleStrokeWidth(byZoom(2f, 4f)),
                    ),
                )
                // The stops on the way: rings in the color of the destination, which is filled.
                style.addLayer(
                    CircleLayer(STOPS_LAYER, STOPS_SOURCE).withProperties(
                        PropertyFactory.circleRadius(byZoom(4f, 7f)),
                        PropertyFactory.circleColor(routeEdge),
                        PropertyFactory.circleStrokeColor(pinColor),
                        PropertyFactory.circleStrokeWidth(byZoom(3f, 5f)),
                    ),
                )
                // The place being looked at, over the destination and under the truck.
                style.addLayer(
                    CircleLayer(PREVIEW_LAYER, PREVIEW_SOURCE).withProperties(
                        PropertyFactory.circleRadius(byZoom(6f, 10f)),
                        PropertyFactory.circleColor(previewColor),
                        PropertyFactory.circleStrokeColor(routeEdge),
                        PropertyFactory.circleStrokeWidth(byZoom(2f, 4f)),
                    ),
                )
                val source = GeoJsonSource(TRUCK_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                style.addSource(source)
                style.addLayer(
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
                truckSource = source
                routeSource = line
                destinationSource = pin
                stopsSource = stops
                previewSource = preview
                styleVersion++
            }
        } catch (e: CancellationException) { throw e }
        catch (e: Exception) {
            logProblem(e)
            currentProblem(uiText(R.string.map_cannot_style))
        }
    }

    // Secret roads and traffic lights are shown or hidden by their layers' visibility: on each new style (it comes from the template) and
    // whenever the setting changes.
    LaunchedEffect(map, styleVersion, showSecretRoads, showTrafficLights) {
        val ready = map ?: return@LaunchedEffect
        if (styleVersion == 0) return@LaunchedEffect
        fun visibility(shown: Boolean) = PropertyFactory.visibility(if (shown) Property.VISIBLE else Property.NONE)
        ready.getStyle { style ->
            for (layer in style.layers) {
                if (layer.id.startsWith(VectorStyle.SECRET_ROAD_LAYER_PREFIX)) layer.setProperties(visibility(showSecretRoads))
                if (layer.id == VectorStyle.TRAFFIC_LIGHT_LAYER) layer.setProperties(visibility(showTrafficLights))
            }
        }
    }

    // The route and where it ends. Nothing is drawn when the PC has none, or none for this map.
    LaunchedEffect(routeSource, destinationSource, route) {
        val line = routeSource ?: return@LaunchedEffect
        val pin = destinationSource ?: return@LaunchedEffect
        if (route == null) {
            line.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
            pin.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
            return@LaunchedEffect
        }
        line.setGeoJson(LineString.fromLngLats(route.points.map { Point.fromLngLat(it.lon, it.lat) }))
        val end = route.destination
        if (end == null) pin.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
        else pin.setGeoJson(Point.fromLngLat(end.lon, end.lat))
    }

    LaunchedEffect(stopsSource, route) {
        val places = route?.stops.orEmpty().mapNotNull { it.at }
        stopsSource?.setGeoJson(FeatureCollection.fromFeatures(places.map { Feature.fromGeometry(Point.fromLngLat(it.lon, it.lat)) }))
    }

    // The place being looked at: its pin, and where the pin is on the screen for the popup over it.
    LaunchedEffect(map, previewSource, focus?.lon, focus?.lat) {
        val ready = map ?: return@LaunchedEffect
        val pin = previewSource ?: return@LaunchedEffect
        val at = focus
        if (at == null) {
            pin.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
            currentFocusScreen(null)
        } else {
            pin.setGeoJson(Point.fromLngLat(at.lon, at.lat))
            val screen = ready.projection.toScreenLocation(LatLng(at.lat, at.lon))
            currentFocusScreen(Offset(screen.x, screen.y))
        }
    }

    // A new place to look at: the camera flies there, as close as it already is or as close as a street is read, and
    // keeps the pin low enough that its popup fits above it.
    LaunchedEffect(map, focus?.tick) {
        val ready = map ?: return@LaunchedEffect
        val target = focus ?: return@LaunchedEffect
        val now = ready.cameraPosition
        val zoom = maxOf(now.zoom, PREVIEW_ZOOM).coerceIn(manifest.tiles.minZoom.toDouble(), manifest.tiles.maxZoom + 4.0)
        // Down the middle of what is left under the headroom. The camera's target is the middle of what its padding leaves.
        val pinY = maxOf((mapView.height - target.bottomInsetPx) * (1 + PREVIEW_HEADROOM) / 2, target.highestPx.toDouble()).coerceAtMost(mapView.height.toDouble())
        val view = CameraPosition.Builder(now)
            .target(LatLng(target.lat, target.lon))
            .zoom(zoom)
            .padding(0.0, maxOf(0.0, pinY * 2 - mapView.height), target.rightInsetPx.toDouble(), maxOf(0.0, mapView.height - pinY * 2))
            .build()
        ready.animateCamera(CameraUpdateFactory.newCameraPosition(view), PREVIEW_FLIGHT_MS)
    }

    // First camera: where it was left if the player had taken it from the truck; otherwise the game's own part of the
    // package while the truck is unknown (the truck's own camera is below).
    LaunchedEffect(map, styleVersion) {
        val ready = map ?: return@LaunchedEffect
        if (styleVersion == 0 || placedCamera) return@LaunchedEffect
        val left = restingCamera?.takeUnless { following }
        if (left != null) {
            val (lat, lon, zoom, bearing, tilt) = left
            val view = CameraPosition.Builder().target(LatLng(lat, lon)).zoom(zoom).bearing(bearing).tilt(tilt).build()
            ready.moveCamera(CameraUpdateFactory.newCameraPosition(view))
            placedCamera = true
        } else if (marker == null) {
            ready.moveCamera(CameraUpdateFactory.newLatLngBounds(manifest.homeBounds().toCamera(), 48))
            ready.moveCamera(CameraUpdateFactory.zoomBy(FIRST_LOOK_ZOOM_IN))
            placedCamera = true
        }
    }

    // While not following (or with no truck to follow), the compass changes only how the map is looked at: tilted,
    // or flat with north up. Where it is and how close stay as the finger left them.
    var shownHeadingUp by remember(mapView) { mutableStateOf(headingUp) }
    LaunchedEffect(map, headingUp) {
        val ready = map ?: return@LaunchedEffect
        if (headingUp == shownHeadingUp) return@LaunchedEffect
        shownHeadingUp = headingUp
        if (following && marker != null) return@LaunchedEffect
        val view = CameraPosition.Builder(ready.cameraPosition).tilt(if (headingUp) FOLLOW_TILT else 0.0)
        if (!headingUp) view.bearing(0.0)
        ready.animateCamera(CameraUpdateFactory.newCameraPosition(view.build()), FOLLOW_GLIDE_MS)
    }
    LaunchedEffect(map, northRequest) {
        val ready = map ?: return@LaunchedEffect
        if (northRequest == 0) return@LaunchedEffect
        val north = CameraPosition.Builder(ready.cameraPosition).bearing(0.0).build()
        ready.animateCamera(CameraUpdateFactory.newCameraPosition(north), FOLLOW_GLIDE_MS)
    }

    // The marker, and the camera while following. It comes with every snapshot, and waits for nothing: no coroutine.
    SideEffect(map, truckSource, marker, following, headingUp, followZoom, bottomInsetPx, topInsetPx, rightInsetPx, viewSize) {
        val ready = map ?: return@SideEffect
        val source = truckSource ?: return@SideEffect
        if (marker == null) {
            source.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
            return@SideEffect
        }
        source.setGeoJson(Feature.fromGeometry(Point.fromLngLat(marker.lon, marker.lat)).also { it.addNumberProperty("bearing", marker.bearingDegrees) })
        if (following) {
            val zoom = followZoom.coerceIn(manifest.tiles.minZoom.toDouble(), manifest.tiles.maxZoom + 4.0)
            // Never more than what the dials leave, however tall the cards grow.
            val top = topInsetPx.coerceIn(0, maxOf(0, mapView.height - bottomInsetPx))
            val ahead = if (headingUp) (mapView.height - bottomInsetPx - top) * LOOK_AHEAD else 0.0
            val update = CameraUpdateFactory.newCameraPosition(
                CameraPosition.Builder().target(LatLng(marker.lat, marker.lon)).zoom(zoom)
                    .tilt(if (headingUp) FOLLOW_TILT else 0.0)
                    .bearing(if (headingUp) marker.bearingDegrees else 0.0)
                    // Turning with the truck, it sits in the lower part of what is left, so the road ahead shows.
                    .padding(0.0, top + ahead, rightInsetPx.toDouble(), bottomInsetPx.toDouble())
                    .build(),
            )
            // The first placement is a cut; after it, the camera glides.
            if (followed) ready.animateCamera(update, FOLLOW_GLIDE_MS) else ready.moveCamera(update)
            placedCamera = true
            followed = true
        }
    }

    AndroidView(factory = { mapView }, modifier = modifier.onSizeChanged { viewSize = it })
}

/** A truck arrow pointing north (up); the symbol layer rotates it by the bearing. */
private fun truckArrow(color: Int, density: Float): Bitmap {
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
    canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = android.graphics.Color.WHITE; style = Paint.Style.STROKE; strokeWidth = 5 * unit })
    return bitmap
}
