package com.akfaiz.cabpilot.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.asString
import com.akfaiz.cabpilot.ui.theme.StatusColors

/** A full screen on the app's background, clear of the system bars. */
@Composable
fun Page(content: @Composable () -> Unit) {
    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Box(Modifier.safeDrawingPadding().padding(24.dp), contentAlignment = Alignment.TopCenter) { content() }
    }
}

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
            Text(
                words,
                color = StatusColors.problem,
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.padding(vertical = 12.dp).semantics { contentDescription = description },
            )
        }
    }
}

/**
 * The top of a screen that is not the map: a back arrow (48 dp to touch), the title and, at the end,
 * the screen's own actions. Every such screen has the same top, so going back is always in the same place. Home has nowhere to go back to,
 * so [onBack] is null there.
 */
@Composable
fun ScreenHeader(title: String, onBack: (() -> Unit)?, actions: @Composable RowScope.() -> Unit = {}) {
    val back = stringResource(R.string.action_back)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (onBack != null) {
            Box(
                Modifier.size(48.dp).clip(CircleShape).semantics { contentDescription = back; role = Role.Button }.clickable(onClick = onBack),
                contentAlignment = Alignment.Center,
            ) { BackGlyph(MaterialTheme.colorScheme.onBackground) }
        }
        Text(title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
        actions()
    }
}

/** An arrow pointing left: "back". */
@Composable
fun BackGlyph(color: Color) {
    Canvas(Modifier.size(24.dp)) {
        val w = size.width
        val h = size.height
        val stroke = Stroke(width = 2.5.dp.toPx(), cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.86f, h * 0.5f), Offset(w * 0.16f, h * 0.5f), strokeWidth = stroke.width, cap = stroke.cap)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.46f, h * 0.2f), strokeWidth = stroke.width, cap = stroke.cap)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.46f, h * 0.8f), strokeWidth = stroke.width, cap = stroke.cap)
    }
}

/** A card on the page: for a thing with a few lines and its own actions, such as one map. */
@Composable
fun InfoCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = modifier.fillMaxWidth().animateContentSize(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { content() }
    }
}
