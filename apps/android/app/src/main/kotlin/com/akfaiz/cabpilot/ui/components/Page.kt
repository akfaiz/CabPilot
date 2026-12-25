package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabShapes
import com.akfaiz.cabpilot.ui.theme.CabType
import com.akfaiz.cabpilot.ui.theme.StatusColors

/**
 * A full screen on the app's background, clear of the system bars. With [toEdge] what is on it goes on to the bottom edge, under
 * the navigation bar, so that a list is not cut off above it: what scrolls then ends with [pageEnd].
 */
@Composable
fun Page(toEdge: Boolean = false, content: @Composable () -> Unit) {
    val sides = WindowInsetsSides.Horizontal + WindowInsetsSides.Top
    val insets = WindowInsets.safeDrawing.only(if (toEdge) sides else sides + WindowInsetsSides.Bottom)
    Box(
        Modifier.fillMaxSize().background(Cab.colors.page).windowInsetsPadding(insets).padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = if (toEdge) 0.dp else 16.dp),
        contentAlignment = Alignment.TopCenter,
    ) { content() }
}

/** The room under the last thing that scrolls on a [Page] that goes to the edge: it comes to rest clear of the navigation bar. */
@Composable
fun pageEnd(): Dp = WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding() + 16.dp

/** A problem in words, in the problem color. It eases in and out, so a message never makes the screen jump. */
@Composable
fun Problem(text: UiText?) {
    AnimatedContent(
        targetState = text,
        transitionSpec = {
            (fadeIn(tween(180)) + expandVertically(tween(220))) togetherWith (fadeOut(tween(120)) + shrinkVertically(tween(180)))
        },
        label = "problem",
    ) { shown ->
        if (shown != null) {
            val words = shown.asString()
            val description = stringResource(R.string.problem_description, words)
            Text(words, color = StatusColors.problem, modifier = Modifier.padding(vertical = 12.dp).semantics { contentDescription = description })
        }
    }
}

/**
 * The top of a screen that is not the map: a back button that is the map's own floating button, the title and, at the
 * end, the screen's own actions. Every such screen has the same top, so going back is always in the same place. Home
 * has nowhere to go back to, so [onBack] is null there.
 */
@Composable
fun ScreenHeader(title: String, onBack: (() -> Unit)?, actions: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        if (onBack != null) PageButton(stringResource(R.string.action_back), onBack) { BackGlyph(it) }
        Text(title, style = CabType.screen, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(start = if (onBack == null) 0.dp else 6.dp).semantics { heading() })
        actions()
    }
}

/** A picture to press on a page: the map's floating button, lying flat. */
@Composable
fun PageButton(description: String, onClick: () -> Unit, enabled: Boolean = true, glyph: @Composable (Color) -> Unit) {
    Panel(Modifier.size(52.dp), shape = CabShapes.button) {
        Box(contentAlignment = Alignment.Center) { GlyphButton(description, onClick, Modifier.fillMaxSize(), enabled = enabled, glyph = glyph) }
    }
}

/** An arrow pointing left: "back". */
@Composable
fun BackGlyph(color: Color) {
    Canvas(Modifier.size(24.dp)) {
        val w = size.width
        val h = size.height
        val line = 2.5.dp.toPx()
        drawLine(color, Offset(w * 0.86f, h * 0.5f), Offset(w * 0.16f, h * 0.5f), strokeWidth = line, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.46f, h * 0.2f), strokeWidth = line, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.46f, h * 0.8f), strokeWidth = line, cap = StrokeCap.Round)
    }
}

/** What a group of cards or rows is about, over it. */
@Composable
fun SectionTitle(words: String, modifier: Modifier = Modifier) {
    Text(words, style = CabType.label, color = Cab.colors.accent, modifier = modifier.padding(top = 8.dp).semantics { heading() })
}

/** A card on the page: for a thing with a few lines and its own actions, such as one map. */
@Composable
fun InfoCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Panel(modifier.fillMaxWidth().animateContentSize()) {
        Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(6.dp), content = content)
    }
}

/** A card of rows that are pressed: each row reaches the card's edges. */
@Composable
fun RowsCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Panel(modifier.fillMaxWidth()) { Column(content = content) }
}
