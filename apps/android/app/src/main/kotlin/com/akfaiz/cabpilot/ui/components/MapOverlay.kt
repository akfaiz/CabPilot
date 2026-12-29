package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors
import com.akfaiz.cabpilot.ui.theme.TabularNumbers

/** The size of a floating button on the map: well above the 48 dp touch minimum, because this is read on a dash. */
val OverlayButtonSize = 56.dp

/** The same in the minimalist layout and on a narrow screen: a small face in the middle of the least a finger can be asked to hit. */
val SmallOverlayButtonSize = 48.dp

private val SmallOverlayButtonFace = 38.dp

private const val SMALL_GLYPH = 0.72f

/** How far a small button's touch area reaches past its face, on every side. */
val SmallOverlayButtonBleed = (SmallOverlayButtonSize - SmallOverlayButtonFace) / 2

/** Whether what floats over the map is drawn small, as in the minimalist layout and on a narrow screen. */
val LocalSmallOverlay = staticCompositionLocalOf { false }

/** How high everything floats over the map: one height, so the shadows agree. */
val OverlayElevation = 6.dp

/** A button floating over the map, in the look of what is around it ([OverlayLook]). [description] is what a screen reader says; [emphasized] is for "on". */
@Composable
fun OverlayButton(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    emphasized: Boolean = false,
    elevated: Boolean = true,
    content: @Composable (Color) -> Unit,
) {
    val inks = buttonInks(emphasized)
    val container by animateColorAsState(inks.ground, tween(200), label = "overlayButtonContainer")
    val ink by animateColorAsState(inks.ink, tween(200), label = "overlayButtonContent")
    if (LocalSmallOverlay.current) {
        // The whole touch area takes the press, and the face alone shows it.
        val presses = remember { MutableInteractionSource() }
        Box(
            modifier
                .requiredSize(SmallOverlayButtonSize)
                .clickable(presses, indication = null, role = Role.Button, onClick = onClick)
                .semantics { contentDescription = description },
            contentAlignment = Alignment.Center,
        ) {
            Box(
                Modifier.size(SmallOverlayButtonFace)
                    .buttonFace(small = true, container, if (elevated) OverlayElevation else 0.dp)
                    .indication(presses, LocalIndication.current),
                contentAlignment = Alignment.Center,
            ) { Box(Modifier.scale(SMALL_GLYPH)) { content(ink) } }
        }
        return
    }
    Box(
        modifier
            .requiredSize(OverlayButtonSize)
            .buttonFace(small = false, container, if (elevated) OverlayElevation else 0.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { content(ink) }
}

/** The frame around the glass of what is a line high, in the LCD layout. */
private val ChipFrame = 3.dp

/** The state pill at the top of the map: a dot in the state's color and its words, never the color alone. The dot breathes while [pulsing] (the app is still trying to connect). */
@Composable
fun StatusChip(words: String, color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    val small = LocalSmallOverlay.current
    // While all is well the dot is one more segment of the display; what is wrong keeps its color there too.
    val dot = if (LocalOverlayLook.current == OverlayLook.LCD && color == StatusColors.live) Lcd.lit else color
    // On black glass the words themselves are lit.
    if (LocalOverlayLook.current == OverlayLook.VFD) {
        return Row(modifier.widthIn(max = 320.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            if (pulsing) StatusDot(color, pulsing = true)
            Text(words, style = if (small) CabType.caption else CabType.label, color = color, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
    // Beside the signs and in the cockpit it is written on the panel itself, as the clock is.
    val cockpit = LocalOverlayLook.current == OverlayLook.COCKPIT
    if (cockpit || LocalOverlayLook.current == OverlayLook.SIGN) {
        return Row(modifier.widthIn(max = 320.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            StatusDot(dot, pulsing = pulsing)
            Text(words, style = if (small || cockpit) CabType.caption else CabType.label, color = if (cockpit) color else Cab.colors.inkQuiet, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
    CardFace(if (small) CabShapes.inner else CabShapes.button, modifier.widthIn(max = 320.dp), ChipFrame) { frame ->
        Row(
            Modifier.heightIn(min = (if (small) 28.dp else 34.dp) - frame * 2).padding(horizontal = (if (small) 11.dp else 14.dp) - frame, vertical = (if (small) 4.dp else 6.dp) - frame),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            StatusDot(dot, pulsing = pulsing)
            Text(words, style = if (small) CabType.caption else CabType.label, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The time of day in the game, beside the state at the top of the map. Dimmed once it is old. */
@Composable
fun GameClock(minuteOfDay: Int, fresh: Boolean, modifier: Modifier = Modifier) {
    val small = LocalSmallOverlay.current
    val time = stringResource(R.string.game_clock, minuteOfDay / 60, minuteOfDay % 60)
    val description = stringResource(R.string.game_clock_description, time)
    val visibility = freshVisibility(fresh)
    if (LocalOverlayLook.current == OverlayLook.VFD) {
        return SegmentWords(time, segmentHeight(if (small) 20.sp else 27.sp), VfdLit, VfdOff, modifier.padding(end = 10.dp).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }, places = 2)
    }
    val cockpit = LocalOverlayLook.current == OverlayLook.COCKPIT
    if (cockpit || LocalOverlayLook.current == OverlayLook.SIGN) {
        // In the cockpit the state stands under it, and not beside it.
        val large = if (cockpit) 25 else 32
        val style = TabularNumbers.copy(fontSize = if (small) 22.sp else large.sp, lineHeight = if (small) 26.sp else (large * 1.19f).sp, fontWeight = FontWeight.Bold)
        return Text(time, modifier.padding(horizontal = if (cockpit) 0.dp else 4.dp).clearAndSetSemantics { contentDescription = description }.graphicsLayer { alpha = visibility.value }, style = style, maxLines = 1, softWrap = false)
    }
    CardFace(if (small) CabShapes.inner else CabShapes.button, modifier.clearAndSetSemantics { contentDescription = description }, ChipFrame) { frame ->
        Row(
            Modifier.heightIn(min = (if (small) 28.dp else 34.dp) - frame * 2).padding(horizontal = (if (small) 11.dp else 14.dp) - frame, vertical = (if (small) 4.dp else 6.dp) - frame).graphicsLayer { alpha = visibility.value },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            MapIcon(R.drawable.ic_schedule, Cab.colors.ink, if (small) 14.dp else 16.dp)
            Figure(time, TabularNumbers.merge(if (small) CabType.caption else CabType.label))
        }
    }
}

/** The dot of a status: it eases from one state's color to the next, and breathes while [pulsing]. */
@Composable
fun StatusDot(color: Color, modifier: Modifier = Modifier, pulsing: Boolean = false) {
    val shown by animateColorAsState(color, tween(300), label = "statusDot")
    // Only while it is asked for: an endless animation asks for every frame, also when nobody looks at its value.
    val breath = if (pulsing) breathing() else null
    Box(modifier.size(10.dp).graphicsLayer { alpha = breath?.value ?: 1f }.background(shown, CircleShape))
}

@Composable
private fun breathing(): State<Float> = rememberInfiniteTransition(label = "statusDotBreath").animateFloat(
    initialValue = 1f,
    targetValue = 0.35f,
    animationSpec = infiniteRepeatable(tween(900, easing = FastOutSlowInEasing), RepeatMode.Reverse),
    label = "statusDotPulse",
)

/** A banner on the map in words: why the truck is not on it or, as a [problem], what went wrong. [action] is what can be done about it. */
@Composable
fun NoticeBanner(words: String, modifier: Modifier = Modifier, problem: Boolean = false, action: (@Composable () -> Unit)? = null) {
    val description = if (problem) stringResource(R.string.problem_description, words) else words
    CardFace(CabShapes.button, modifier.widthIn(max = 420.dp), ChipFrame) { frame ->
        Column(Modifier.padding(horizontal = 16.dp - frame, vertical = 11.dp - frame), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                words,
                style = CabType.note,
                color = if (problem) Cab.colors.danger else Cab.colors.ink,
                modifier = Modifier.semantics { contentDescription = description },
            )
            action?.invoke()
        }
    }
}
