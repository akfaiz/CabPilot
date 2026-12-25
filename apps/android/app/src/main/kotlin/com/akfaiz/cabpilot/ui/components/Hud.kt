package com.akfaiz.cabpilot.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Density
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.DashboardStyle

/**
 * How far the cards that are read at a glance while driving grow with the text size setting. Larger text still shows
 * larger, but a card at twice the size would take over a phone's screen and push the map and its buttons out.
 */
const val HudMaxFontScale = 1.5f

/** Shows [content] with text growing no further than [HudMaxFontScale]. */
@Composable
fun HudScale(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, minOf(density.fontScale, HudMaxFontScale)), content = content)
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
val LocalPanelStyle = staticCompositionLocalOf<DashboardStyle?> { null }
