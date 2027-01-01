package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.offset
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle

/**
 * How far the cards that are read at a glance while driving grow with the text size setting. Larger text still shows
 * larger, but a card at twice the size would take over a phone's screen and push the map and its buttons out.
 */
const val HudMaxFontScale = 1.5f

/**
 * How large the cards over the map are on a wide screen, as a share of the sizes they are written with: enough to read at a glance, and
 * they leave the road ahead more of the map. The minimalist layout has small cards of its own.
 */
const val CARD_SHARE = 0.9f

/** Shows [content] with text growing no further than [HudMaxFontScale], and all of it at a [share] of its size. */
@Composable
fun HudScale(share: Float = 1f, content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density * share, minOf(density.fontScale, HudMaxFontScale)), content = content)
}

/** What a screen reader says of a reading or a card, which can be pressed for its details where [onClick] is given. */
@Composable
internal fun Modifier.describedButton(description: String, onClick: (() -> Unit)?): Modifier {
    val label = onClick?.let { stringResource(R.string.detail_show) }
    // Cleared semantics take the press with them, so it is said again here.
    return clearAndSetSemantics {
        contentDescription = description
        if (onClick != null) {
            role = Role.Button
            onClick(label) {
                onClick()
                true
            }
        }
    }
}

/** [Modifier.clickable] where there is something to do. It goes on the face, so the press is drawn in its shape. */
internal fun Modifier.pressable(onClick: (() -> Unit)?): Modifier = if (onClick == null) this else clickable(onClick = onClick)

/** The dashboard whose panel the small cards stand on; null over the map. On a panel nothing floats: they are a part of it, in its style. */
val LocalDashboardStyle = staticCompositionLocalOf<DashboardStyle?> { null }

/**
 * How a needle, a ring or a scale goes after the truck's figures. A spring keeps its speed when the next value comes, some twenty times a second; a
 * tween would start from rest each time and move in jerks.
 */
@Composable
internal fun followReading(target: Float, label: String): State<Float> =
    animateFloatAsState(target, spring(stiffness = Spring.StiffnessLow, visibilityThreshold = 0.001f), label = label)

/** Old values are dimmed, so nothing that stopped ever looks current. */
@Composable
internal fun freshVisibility(fresh: Boolean): State<Float> = animateFloatAsState(if (fresh) 1f else 0.45f, tween(300), label = "fresh")

/** Room around something, and none around what shows nothing: that stays without height. */
internal fun Modifier.paddingUnlessEmpty(horizontal: Dp, vertical: Dp) = layout { measurable, constraints ->
    val x = horizontal.roundToPx()
    val y = vertical.roundToPx()
    val inside = measurable.measure(constraints.offset(-x * 2, -y * 2))
    if (inside.height == 0) layout(inside.width + x * 2, 0) {} else layout(inside.width + x * 2, inside.height + y * 2) { inside.place(x, y) }
}
