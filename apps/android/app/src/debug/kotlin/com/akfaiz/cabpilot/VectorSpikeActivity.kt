package com.akfaiz.cabpilot

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Gravity
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.graphics.createBitmap
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.data.fileMatchesDigest
import java.io.File
import kotlinx.serialization.json.Json
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.Point

/**
 * Spike S6, debug builds only. Reads a package that was pushed to the app's external files
 * directory, verifies it like a client must (size, SHA-256, metadata), hands the path to MapLibre with an
 * APK-bundled style, draws a marker from a recorded drive, and can measure what the renderer draws under
 * the marker. Nothing here touches the network or the pairing flow.
 *
 * Extras (adb shell am start -n com.akfaiz.cabpilot/.VectorSpikeActivity ...):
 *  files     base name of `<files>.pmtiles`, `<files>.manifest.json`, `<files>.drive.csv` (default "spike")
 *  style     "light" | "dark" (default dark)
 *  form      how the package path becomes a source URL: 0 `pmtiles://file:///abs`, 1 `pmtiles:///abs` (default 0)
 *  mode      "show" (static position at `index`), "play" (replay the drive), "verify" (measure every `step`th position)
 *  index     position row for show mode (default 0)
 *  step      rows to skip per frame in play and verify mode (default 1 and 10)
 *  hud       false hides the status text (default true)
 *  zoom      camera zoom (default 16.5), tilt degrees (default 0), headingUp (default false)
 */
class VectorSpikeActivity : Activity() {
    private lateinit var mapView: MapView
    private lateinit var status: TextView
    private val handler = Handler(Looper.getMainLooper())
    private val json = Json { ignoreUnknownKeys = true }
    private val lines = mutableListOf<String>()
    private var drive: List<DoubleArray> = emptyList()
    private lateinit var manifest: VectorManifest

    private fun say(text: String) {
        @SuppressLint("LogNotTimber") // debug-only spike, read with `adb logcat -s CabPilotS6`; the app has no logging library
        fun log() = Log.i(TAG, text)
        log()
        lines += text
        status.text = lines.takeLast(8).joinToString("\n")
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        MapLibre.getInstance(this)
        mapView = MapView(this)
        status = TextView(this).apply {
            setTextColor(Color.WHITE)
            setBackgroundColor(0x99000000.toInt())
            textSize = 11f
            setPadding(12, 8, 12, 8)
        }
        setContentView(FrameLayout(this).apply {
            addView(mapView)
            addView(status, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START))
        })
        if (!intent.getBooleanExtra("hud", true)) status.visibility = android.view.View.GONE
        mapView.onCreate(savedInstanceState)

        val base = intent.getStringExtra("files") ?: "spike"
        val dir = getExternalFilesDir(null) ?: return say("FAIL no external files directory")
        val packageFile = File(dir, "$base.pmtiles")
        val styleName = intent.getStringExtra("style") ?: "dark"
        try {
            manifest = json.decodeFromString(File(dir, "$base.manifest.json").readText())
            say("manifest ok: ${manifest.game} ${manifest.module}, ${manifest.tiles.minZoom}..${manifest.tiles.maxZoom}, ${manifest.tileCount} tiles")
            // The same checks a client must do before handing a file to the renderer (map-package).
            check(fileMatchesDigest(packageFile, manifest.packageSize, manifest.sha256)) { "size or SHA-256 differ from the manifest" }
            VectorPackage.verified(manifest, packageFile)
            say("package verified: ${packageFile.length()} bytes, sha256 ok, metadata ok")
        } catch (e: Exception) {
            return say("FAIL ${e.message}")
        }
        val csv = File(dir, "$base.drive.csv")
        if (csv.isFile) {
            drive = csv.readLines().drop(1).filter { it.isNotBlank() }.map { row -> row.split(",").map { it.toDouble() }.toDoubleArray() }
            say("drive: ${drive.size} positions")
        }

        val path = packageFile.absolutePath
        val url = when (intent.getIntExtra("form", 0)) {
            1 -> "pmtiles://$path"
            else -> "pmtiles://file://$path"
        }
        mapView.addOnDidFailLoadingMapListener { say("MAP LOAD ERROR: $it") }
        mapView.getMapAsync { map ->
            val json = assets.open("styles/$styleName.json").bufferedReader().use { it.readText() }.replace("{{TILES_URL}}", url)
                .replace("{{HEIGHTS_URL}}", url.replace(Regex("\\.pmtiles$"), ".heights.pmtiles"))
            map.setStyle(Style.Builder().fromJson(json)) { style -> onStyle(map, style) }
        }
    }

    private fun onStyle(map: MapLibreMap, style: Style) {
        say("style loaded (${style.layers.size} layers, source ${style.sources.joinToString { it.id }})")
        style.addImage("truck-arrow", arrow())
        val source = GeoJsonSource("truck")
        style.addSource(source)
        style.addLayer(
            SymbolLayer("truck-layer", "truck").withProperties(
                PropertyFactory.iconImage("truck-arrow"),
                PropertyFactory.iconRotate(Expression.get("bearing")),
                PropertyFactory.iconRotationAlignment("map"),
                PropertyFactory.iconAllowOverlap(true),
                PropertyFactory.iconIgnorePlacement(true),
            ),
        )
        if (drive.isEmpty()) return say("no drive file: only the map is shown")
        val zoom = intent.getFloatExtra("zoom", 16.5f).toDouble()
        val tilt = intent.getFloatExtra("tilt", 0f).toDouble()
        val headingUp = intent.getBooleanExtra("headingUp", false)

        /** Places marker and camera at a position row; returns the synthetic longitude and latitude. */
        fun place(row: Int, cameraZoom: Double, up: Boolean): LatLng? {
            val (x, z, turns) = drive[row.coerceIn(0, drive.lastIndex)].let { Triple(it[0], it[1], it[2]) }
            val lonLat = manifest.projection.toLonLat(x, z) ?: return null // outside the extent: no marker, no camera move
            val bearing = Display.compassBearingDegrees(turns * 2 * Math.PI)
            val at = LatLng(lonLat.lat, lonLat.lon)
            source.setGeoJson(Feature.fromGeometry(Point.fromLngLat(lonLat.lon, lonLat.lat)).also { it.addNumberProperty("bearing", bearing) })
            map.moveCamera(CameraUpdateFactory.newCameraPosition(
                CameraPosition.Builder().target(at).zoom(cameraZoom).tilt(tilt).bearing(if (up) bearing else 0.0).build(),
            ))
            return at
        }

        when (intent.getStringExtra("mode") ?: "show") {
            "play" -> {
                val step = intent.getIntExtra("step", 1)
                var row = 0
                val tick = object : Runnable {
                    override fun run() {
                        place(row, zoom, headingUp)
                        row += step
                        if (row <= drive.lastIndex) handler.postDelayed(this, 50) else say("replay finished")
                    }
                }
                tick.run()
            }
            "verify" -> verify(map, zoom = 17.0, step = intent.getIntExtra("step", 10), place = ::place)
            else -> {
                val row = intent.getIntExtra("index", 0)
                place(row, zoom, headingUp)
                say("showing position $row of ${drive.size}, ${if (headingUp) "heading up" else "north up"}, zoom $zoom, tilt $tilt")
            }
        }
    }

    /**
     * Steps through the drive at zoom 17, north up. After each fully rendered frame it asks the renderer
     * which road features it drew within 3 m and within 10 m of the marker's screen position. This is the
     * renderer-side counterpart of the desktop check: rendered road width adds to the reach, so it reads
     * generously; the exact distances are in the Python verification.
     */
    private fun verify(map: MapLibreMap, zoom: Double, step: Int, place: (Int, Double, Boolean) -> LatLng?) {
        val roads = arrayOf("roads-local", "roads-junction", "roads-main", "roads-motorway")
        val fills = arrayOf("prefabs-light", "prefabs-dark", "prefabs-green", "prefabs-other")
        var row = 0
        var measured = 0
        var within3 = 0
        var within10 = 0
        var inFill = 0
        var onMap = 0
        val offsets = mutableListOf<Double>()
        var retries = 0
        var unsettled = 0
        var skipped = 0
        lateinit var listener: MapView.OnDidFinishRenderingFrameListener
        fun next() {
            if (row > drive.lastIndex) {
                mapView.removeOnDidFinishRenderingFrameListener(listener)
                val sorted = offsets.sorted()
                fun at(q: Double) = if (sorted.isEmpty()) Double.NaN else sorted[((sorted.size - 1) * q).toInt()]
                val text = "VERIFY n=$measured skipped=$skipped unsettled=$unsettled within3m=$within3 (${pct(within3, measured)}) within10m=$within10 (${pct(within10, measured)}) insideArea=$inFill (${pct(inFill, measured)}) onMap=$onMap (${pct(onMap, measured)}) " +
                    "markerOffsetPx median=${"%.2f".format(at(0.5))} p95=${"%.2f".format(at(0.95))} max=${"%.2f".format(at(1.0))}"
                say(text)
                File(getExternalFilesDir(null), "s6-verify.txt").writeText(text + "\n")
                return
            }
            if (place(row, zoom, false) == null) { skipped++; row += step; return next() }
        }
        listener = MapView.OnDidFinishRenderingFrameListener { fully, _, _ ->
            if (!fully || row > drive.lastIndex) return@OnDidFinishRenderingFrameListener
            val (x, z) = drive[row].let { it[0] to it[1] }
            val lonLat = manifest.projection.toLonLat(x, z) ?: return@OnDidFinishRenderingFrameListener
            val at = LatLng(lonLat.lat, lonLat.lon)
            val screen = map.projection.toScreenLocation(at)
            val metersPerPixel = map.projection.getMetersPerPixelAtLatitude(lonLat.lat)
            fun drawn(meters: Double): Boolean {
                val r = (meters / metersPerPixel).toFloat()
                return map.queryRenderedFeatures(RectF(screen.x - r, screen.y - r, screen.x + r, screen.y + r), *roads).isNotEmpty()
            }
            // The camera is centered on the marker, so it must be at the middle of the view. If it is not yet
            // (a frame drawn before the camera move took effect), wait for the next frame instead of measuring.
            val offset = Math.hypot((screen.x - mapView.width / 2f).toDouble(), (screen.y - mapView.height / 2f).toDouble())
            if (offset > 3.0 && retries < 20) { retries++; return@OnDidFinishRenderingFrameListener }
            if (offset > 3.0) unsettled++
            retries = 0
            measured++
            offsets += offset
            val road3 = drawn(3.0)
            val road10 = drawn(10.0)
            // Inside a drawn area: a 3 px box around the marker (a point query, not a reach).
            val filled = map.queryRenderedFeatures(RectF(screen.x - 1.5f, screen.y - 1.5f, screen.x + 1.5f, screen.y + 1.5f), *fills).isNotEmpty()
            if (road3) within3++
            if (road10) within10++
            if (filled) inFill++
            if (road10 || filled) onMap++
            row += step
            handler.post { next() }
        }
        mapView.addOnDidFinishRenderingFrameListener(listener)
        next()
    }

    private fun pct(a: Int, b: Int) = if (b == 0) "n/a" else "%.1f%%".format(100.0 * a / b)

    /** A truck arrow pointing north (up); the layer rotates it by the bearing. */
    private fun arrow(): Bitmap {
        val size = 72
        val bitmap = createBitmap(size, size)
        val canvas = Canvas(bitmap)
        val path = Path().apply {
            moveTo(size / 2f, 4f)
            lineTo(size - 12f, size - 6f)
            lineTo(size / 2f, size * 0.72f)
            lineTo(12f, size - 6f)
            close()
        }
        canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(0x2e, 0xa0, 0xff) })
        canvas.drawPath(path, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.WHITE; style = Paint.Style.STROKE; strokeWidth = 4f })
        return bitmap
    }

    override fun onStart() { super.onStart(); mapView.onStart() }
    override fun onResume() { super.onResume(); mapView.onResume() }
    override fun onPause() { mapView.onPause(); super.onPause() }
    override fun onStop() { mapView.onStop(); super.onStop() }
    override fun onLowMemory() { super.onLowMemory(); mapView.onLowMemory() }
    override fun onDestroy() { mapView.onDestroy(); super.onDestroy() }
    override fun onSaveInstanceState(outState: Bundle) { super.onSaveInstanceState(outState); mapView.onSaveInstanceState(outState) }

    private companion object {
        const val TAG = "CabPilotS6"
    }
}
