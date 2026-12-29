package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.TelemetryWidget
import com.akfaiz.cabpilot.ui.theme.CabShapes

/*
 * The classic layout's readings: black instruments in chrome rims, with white figures and red needles, the same in
 * either theme. They share their colors, needle and hub with the retro dashboard (DialParts.kt), but have thinner rims and larger
 * figures, as they are small and lie on a map. Everything on a dial is a share of its size.
 */

private fun speedScale(max: Int) = DialScale(max, step = 20, minorStep = 5, start = 152f, sweep = 236f)

private val RpmScale = DialScale(max = RPM_MAX, step = 1000, minorStep = 250, start = 165f, sweep = 210f)

private val FuelScale = DialScale(max = 100, step = 50, minorStep = 25, start = 150f, sweep = 240f)

private val ClassicNeedle = NeedleShape(root = 0.02f, tip = 0.007f, end = 0.875f, hub = 0.06f)

/** The signs in the corners of the speed's dial are this share of it: as large as they can be without lying on its scale. */
private const val CORNER_SIGN = 0.26f

/** The speed on a needle and in figures, with the cruise control's set speed and the road's limit in the corners the round dial leaves free. */
@Composable
internal fun ClassicSpeed(readings: Readings, limit: Int?, cruise: Int?, size: Dp, visibility: State<Float>) {
    val speed = readings.speed
    val sign = size * CORNER_SIGN
    val scale = speedScale(LocalUnits.current.speedDialMax)
    Box {
        ClassicDial(size, speedDescription(readings), visibility) {
            Ticks(scale)
            if (speed != null) Needle(scale, speed.toFloat(), ClassicNeedle)
            Numbers(scale, size * 0.092f) { it.toString() }
            DialFigure(speedWords(readings), 0.735f, size, size * 0.2f, if (readings.overLimit) AlertInk else DialInk)
            DialUnit(stringResource(LocalUnits.current.speedWord), 0.868f, size)
        }
        cruise?.let { CruiseBadge(it, sign, Modifier.align(Alignment.BottomStart).shadow(OverlayElevation, CircleShape), visibility) }
        limit?.let { LimitSign(it, sign, Modifier.align(Alignment.BottomEnd), visibility) }
    }
}

/** An engine's dial from this size on says what its scale counts. */
private val ScaleWordsFrom = 100.dp

/** The engine's speed on a needle, with where it runs best and too fast. The gear is the large figure on it, where it is shown. */
@Composable
internal fun ClassicEngine(readings: Readings, size: Dp, visibility: State<Float>) {
    val rpm = readings.rpm
    ClassicDial(size, engineDescription(readings), visibility) {
        Ticks(RpmScale, listOf(RpmBest to BestGreen, RpmTooFast to SignRed))
        // To the side, where no needle stands at the speeds an engine is driven at. A small dial has no room for it, and says the same in figures.
        if (size >= ScaleWordsFrom) At(0.44f, size, x = 0.7f) { Text(stringResource(R.string.rpm_scale), style = dialText((size * 0.068f).coerceAtLeast(SmallestWords)), color = DialInkQuiet, maxLines = 1, softWrap = false) }
        if (rpm != null) Needle(RpmScale, rpm.toFloat(), ClassicNeedle)
        Numbers(RpmScale, size * 0.1f) { (it / 1000).toString() }
        if (readings.shows(TelemetryWidget.GEAR)) {
            DialFigure(readings.gear, 0.66f, size, size * 0.165f, DialInk)
            DialFigure(rpmWords(readings), 0.798f, size, size * 0.105f, DialInk)
        } else {
            DialFigure(rpmWords(readings), 0.745f, size, size * 0.17f, DialInk)
        }
        DialUnit(stringResource(R.string.unit_rpm), 0.89f, size)
    }
}

/** The fuel, or the battery of an electric truck, on a needle, red where it is low. */
@Composable
internal fun ClassicFuel(readings: Readings, size: Dp, visibility: State<Float>, onClick: () -> Unit) {
    val percent = readings.fuelPercent
    val empty = stringResource(R.string.fuel_dial_empty)
    val half = stringResource(R.string.fuel_dial_half)
    val full = stringResource(R.string.fuel_dial_full)
    val ink = if (readings.fuelAlert) AlertInk else DialInk
    ClassicDial(size, fuelDescription(readings), visibility, onClick) {
        Ticks(FuelScale)
        // Under the hub, where the needle never goes.
        At(0.665f, size) { EnergyGlyph(readings.electric, ink, size * 0.16f) }
        if (percent != null) Needle(FuelScale, percent.toFloat(), ClassicNeedle)
        Numbers(FuelScale, size * 0.12f) {
            when (it) {
                0 -> empty
                FuelScale.max -> full
                else -> half
            }
        }
        DialFigure(fuelWords(readings), 0.825f, size, size * 0.165f, ink)
    }
}

/** The gear on its own, where the engine's dial is not shown: a plate of the same make. [engine] is how wide that dial would be. */
@Composable
internal fun ClassicGear(readings: Readings, engine: Dp, visibility: State<Float>) {
    val description = stringResource(R.string.map_gear_description, readings.gear)
    Box(
        Modifier.clearAndSetSemantics { contentDescription = description }.face(CabShapes.pill, Color.Transparent, elevation = OverlayElevation)
            .pointerInput(Unit) {}.drawBehind { drawRect(Chrome) }.padding(engine * RIM / 2).face(CabShapes.pill, DialBlack),
    ) {
        Text(
            readings.gear, Modifier.padding(horizontal = engine * 0.1f, vertical = engine * 0.02f).graphicsLayer { alpha = visibility.value },
            style = dialText(engine * 0.185f, FontWeight.Bold), color = DialInk, maxLines = 1, softWrap = false,
        )
    }
}

/** The rim is this share of a dial's width on both sides together. */
private const val RIM = 0.07f

/** A black face in a chrome rim that floats over the map; what is on it is dimmed by [visibility], the face never. */
@Composable
private fun ClassicDial(size: Dp, description: String, visibility: State<Float>, onClick: (() -> Unit)? = null, content: @Composable BoxScope.() -> Unit) {
    Box(Modifier.size(size).describedButton(description, onClick).face(CircleShape, DialBlackEdge, elevation = OverlayElevation).pointerInput(Unit) {}.drawBehind { chromeRim(RIM) }) {
        Box(Modifier.fillMaxSize().pressable(onClick).graphicsLayer { alpha = visibility.value }, content = content)
    }
}

/** The black face of an instrument in its chrome rim, which is [share] of the width on both sides together. */
internal fun DrawScope.chromeRim(share: Float) {
    val r = size.width / 2
    drawCircle(ChromeRing, r)
    // A dark line parts the metal from the face.
    drawCircle(Color(0xFF050506), r * (1 - share))
    val face = r * (1 - share - 0.015f)
    drawCircle(Brush.radialGradient(0.3f to DialBlack, 1f to DialBlackEdge, radius = face), face)
}

@Composable
private fun BoxScope.DialFigure(words: String, y: Float, dial: Dp, height: Dp, color: Color) {
    At(y, dial) { Text(words, style = dialText(height, FontWeight.Bold), color = color, maxLines = 1, softWrap = false) }
}

@Composable
private fun BoxScope.DialUnit(words: String, y: Float, dial: Dp) {
    At(y, dial) { Text(words, style = dialText((dial * 0.078f).coerceAtLeast(SmallestWords)), color = DialInkQuiet, maxLines = 1, softWrap = false) }
}

/** The ticks of a dial, and its colored bands. A layer of its own, so the needle over it moves without drawing them again. */
@Composable
private fun Ticks(scale: DialScale, bands: List<Pair<ClosedFloatingPointRange<Float>, Color>> = emptyList()) {
    Spacer(
        Modifier.fillMaxSize().graphicsLayer().drawBehind {
            for ((range, color) in bands) band(color, scale, range, inset = 0.053f, width = 0.026f)
            for (value in 0..scale.max step scale.minorStep) {
                val degrees = scale.degrees(value.toFloat())
                val major = value % scale.step == 0
                drawLine(DialInk, onDial(degrees, 0.445f), onDial(degrees, if (major) 0.39f else 0.415f), strokeWidth = size.width * (if (major) 0.016f else 0.008f))
            }
        },
    )
}

/** The numbers of a dial, over the needle, which so never hides the one it points at. Laid out once per size, not with each new reading. */
@Composable
private fun Numbers(scale: DialScale, height: Dp, words: (Int) -> String) {
    val measurer = rememberTextMeasurer(cacheSize = 16)
    val style = dialText(height, FontWeight.SemiBold)
    Spacer(
        Modifier.fillMaxSize().graphicsLayer().drawWithCache {
            val labels = dialLabels(measurer, scale, style, radius = 0.372f, words)
            onDrawBehind { for ((text, topLeft) in labels) drawText(text, color = DialInk, topLeft = topLeft) }
        },
    )
}
