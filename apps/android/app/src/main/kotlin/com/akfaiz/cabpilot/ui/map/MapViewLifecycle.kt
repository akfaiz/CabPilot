package com.akfaiz.cabpilot.ui.map

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.akfaiz.cabpilot.core.data.VectorPackage
import org.maplibre.android.MapLibre
import org.maplibre.android.maps.MapView

/** A map view for this package, which lives as long as the screen it is on. */
@Composable
internal fun rememberMapView(pkg: VectorPackage): MapView {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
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
    return mapView
}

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
