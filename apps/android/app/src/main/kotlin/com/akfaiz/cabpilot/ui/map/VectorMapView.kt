package com.akfaiz.cabpilot.ui.map

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.core.domain.LiveMarker
import com.akfaiz.cabpilot.core.presentation.RouteOnMap
import com.akfaiz.cabpilot.ui.theme.LocalDarkTheme
import com.akfaiz.cabpilot.ui.uiText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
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
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.LineString
import org.maplibre.geojson.Point
import kotlin.coroutines.resume

private const val TRUCK_IMAGE = "truck-arrow"
private const val TRUCK_SOURCE = "truck"
private const val TRUCK_LAYER = "truck-layer"
private const val ROUTE_SOURCE = "route"
private const val ROUTE_CASING_LAYER = "route-casing"
private const val ROUTE_LAYER = "route-line"
private const val DESTINATION_SOURCE = "destination"
private const val DESTINATION_LAYER = "destination-pin"
/** Street level. Following always shows this; a finger that changes the zoom ends following. */
private const val FOLLOW_ZOOM = 17.0

/** How far the camera tilts while the map turns with the truck, and how much of the height is kept below it for the road ahead. */
private const val FOLLOW_TILT = 45.0
private const val LOOK_AHEAD = 0.28

/** The camera glides to each new position of the truck instead of jumping, so the road ahead moves smoothly. */
private const val FOLLOW_GLIDE_MS = 280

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
    onProblem: (UiText) -> Unit,
    modifier: Modifier = Modifier,
    /** The CabPilot route to draw (already through the identity gate, `routeOnMap`), or null. */
    route: RouteOnMap? = null,
    /** A press and hold on the map, at this synthetic longitude and latitude. */
    onLongPress: (lon: Double, lat: Double) -> Unit = { _, _ -> },
    /** The camera's bearing, degrees clockwise from north, each time it moves. */
    onBearingChange: (Float) -> Unit = {},
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val manifest = pkg.manifest
    // The map follows the app's own theme (its setting, not the device's), so it never clashes with the screen around it.
    val dark = LocalDarkTheme.current
    val truckColor = MaterialTheme.colorScheme.primary.toArgb()
    val currentFollowingChange by rememberUpdatedState(onFollowingChange)
    val currentProblem by rememberUpdatedState(onProblem)
    val currentLongPress by rememberUpdatedState(onLongPress)
    val currentBearingChange by rememberUpdatedState(onBearingChange)
    val routeColor = MaterialTheme.colorScheme.tertiary.toArgb()
    val pinColor = MaterialTheme.colorScheme.error.toArgb()
    // The edge of the route is the page's own surface: white on the light map, deep navy on the dark one, never a glare.
    val routeEdge = MaterialTheme.colorScheme.surface.toArgb()

    val mapView = remember(pkg) {
        MapLibre.getInstance(context.applicationContext)
        MapView(context)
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
    var placedCamera by remember(mapView) { mutableStateOf(false) }
    var followed by remember(mapView) { mutableStateOf(false) }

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
            val report = { currentBearingChange(ready.cameraPosition.bearing.toFloat()) }
            ready.addOnCameraMoveListener { report() }
            ready.addOnCameraIdleListener { report() }
            report()
            ready.addOnMapLongClickListener { at ->
                currentLongPress(at.longitude, at.latitude)
                true
            }
            map = ready
        } catch (e: CancellationException) { throw e }
        catch (e: Exception) { currentProblem(e.message?.let(UiText::Raw) ?: uiText(R.string.map_cannot_start)) }
    }

    // The style, again whenever the light or dark theme changes. The truck layer lives in the style, so it is added each time.
    LaunchedEffect(map, pkg, dark) {
        val ready = map ?: return@LaunchedEffect
        try {
            val template = context.assets.open("styles/${if (dark) "dark" else "light"}.json").bufferedReader().use { it.readText() }
            val json = VectorStyle.build(template, pkg.file.absolutePath)
            val logos = withContext(Dispatchers.IO) { CompanyLogos.load(pkg.file) }
            truckSource = null
            routeSource = null
            destinationSource = null
            ready.setStyle(Style.Builder().fromJson(json)) { style ->
                style.addImage(TRUCK_IMAGE, truckArrow(truckColor))
                for ((name, bitmap) in logos) style.addImage(name, bitmap)
                // The route and its destination go under the truck.
                val line = GeoJsonSource(ROUTE_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                val pin = GeoJsonSource(DESTINATION_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                style.addSource(line)
                style.addSource(pin)
                style.addLayer(
                    LineLayer(ROUTE_CASING_LAYER, ROUTE_SOURCE).withProperties(
                        PropertyFactory.lineColor(routeEdge),
                        PropertyFactory.lineWidth(10f),
                        PropertyFactory.lineCap("round"),
                        PropertyFactory.lineJoin("round"),
                    ),
                )
                style.addLayer(
                    LineLayer(ROUTE_LAYER, ROUTE_SOURCE).withProperties(
                        PropertyFactory.lineColor(routeColor),
                        PropertyFactory.lineWidth(6f),
                        PropertyFactory.lineCap("round"),
                        PropertyFactory.lineJoin("round"),
                    ),
                )
                style.addLayer(
                    CircleLayer(DESTINATION_LAYER, DESTINATION_SOURCE).withProperties(
                        PropertyFactory.circleRadius(9f),
                        PropertyFactory.circleColor(pinColor),
                        PropertyFactory.circleStrokeColor(routeEdge),
                        PropertyFactory.circleStrokeWidth(4f),
                    ),
                )
                val source = GeoJsonSource(TRUCK_SOURCE, FeatureCollection.fromFeatures(emptyList()))
                style.addSource(source)
                style.addLayer(
                    SymbolLayer(TRUCK_LAYER, TRUCK_SOURCE).withProperties(
                        PropertyFactory.iconImage(TRUCK_IMAGE),
                        PropertyFactory.iconRotate(Expression.get("bearing")),
                        PropertyFactory.iconRotationAlignment("map"),
                        PropertyFactory.iconAllowOverlap(true),
                        PropertyFactory.iconIgnorePlacement(true),
                    ),
                )
                truckSource = source
                routeSource = line
                destinationSource = pin
                styleVersion++
            }
        } catch (e: CancellationException) { throw e }
        catch (e: Exception) { currentProblem(e.message?.let(UiText::Raw) ?: uiText(R.string.map_cannot_style)) }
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
        line.setGeoJson(LineString.fromLngLats(route.line.map { Point.fromLngLat(it.lon, it.lat) }))
        val end = route.destination
        if (end == null) pin.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
        else pin.setGeoJson(Point.fromLngLat(end.lon, end.lat))
    }

    // First camera: on the truck if it is known, otherwise the whole package.
    LaunchedEffect(map, styleVersion) {
        val ready = map ?: return@LaunchedEffect
        if (styleVersion == 0 || placedCamera) return@LaunchedEffect
        if (marker == null) {
            val b = manifest.projection.lonLatBounds()
            ready.moveCamera(CameraUpdateFactory.newLatLngBounds(LatLngBounds.Builder().include(LatLng(b.south, b.west)).include(LatLng(b.north, b.east)).build(), 48))
            placedCamera = true
        }
    }

    // With no truck to follow, a press on the compass still answers: north goes back up, tilted or flat.
    var shownHeadingUp by remember(mapView) { mutableStateOf(headingUp) }
    LaunchedEffect(map, headingUp) {
        val ready = map ?: return@LaunchedEffect
        if (headingUp == shownHeadingUp) return@LaunchedEffect
        shownHeadingUp = headingUp
        if (marker != null) return@LaunchedEffect
        val level = CameraPosition.Builder(ready.cameraPosition).tilt(if (headingUp) FOLLOW_TILT else 0.0).bearing(0.0).build()
        ready.animateCamera(CameraUpdateFactory.newCameraPosition(level), FOLLOW_GLIDE_MS)
    }

    // The marker, and the camera while following.
    LaunchedEffect(map, truckSource, marker, following, headingUp) {
        val ready = map ?: return@LaunchedEffect
        val source = truckSource ?: return@LaunchedEffect
        if (marker == null) {
            source.setGeoJson(FeatureCollection.fromFeatures(emptyList()))
            return@LaunchedEffect
        }
        source.setGeoJson(Feature.fromGeometry(Point.fromLngLat(marker.lon, marker.lat)).also { it.addNumberProperty("bearing", marker.bearingDegrees) })
        if (following) {
            val zoom = FOLLOW_ZOOM.coerceIn(manifest.tiles.minZoom.toDouble(), manifest.tiles.maxZoom + 4.0)
            val update = CameraUpdateFactory.newCameraPosition(
                CameraPosition.Builder().target(LatLng(marker.lat, marker.lon)).zoom(zoom)
                    .tilt(if (headingUp) FOLLOW_TILT else 0.0)
                    .bearing(if (headingUp) marker.bearingDegrees else 0.0)
                    // Turning with the truck, it sits in the lower part of the screen so the road ahead shows.
                    .padding(0.0, if (headingUp) mapView.height * LOOK_AHEAD else 0.0, 0.0, 0.0)
                    .build(),
            )
            // The first placement is a cut; after it, the camera glides.
            if (followed) ready.animateCamera(update, FOLLOW_GLIDE_MS) else ready.moveCamera(update)
            placedCamera = true
            followed = true
        }
    }

    AndroidView(factory = { mapView }, modifier = modifier)
}

/** A truck arrow pointing north (up); the symbol layer rotates it by the bearing. */
private fun truckArrow(color: Int): Bitmap {
    val size = 96
    val bitmap = createBitmap(size, size)
    val canvas = Canvas(bitmap)
    val path = Path().apply {
        moveTo(size / 2f, 6f)
        lineTo(size - 16f, size - 8f)
        lineTo(size / 2f, size * 0.72f)
        lineTo(16f, size - 8f)
        close()
    }
    canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = color })
    canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = android.graphics.Color.WHITE; style = Paint.Style.STROKE; strokeWidth = 5f })
    return bitmap
}
