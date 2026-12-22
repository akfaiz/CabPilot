package com.akfaiz.cabpilot.ui.theme

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.HoverInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private const val PRESSED = 0.14f
private const val FOCUSED = 0.12f
private const val HOVERED = 0.06f

/**
 * How everything that can be pressed answers a finger: its whole face darkens (or, on a dark card, lightens) at once
 * and lets go slowly, so even a quick tap at arm's length is seen. A keyboard's focus and a mouse shade it as well.
 */
data class PressShade(private val ink: Color) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = ShadeNode(interactionSource, ink)
}

private class ShadeNode(private val source: InteractionSource, private val ink: Color) : Modifier.Node(), DrawModifierNode {
    private val shade = Animatable(0f)

    override fun onAttach() {
        coroutineScope.launch {
            var fading: Job? = null
            var presses = 0
            var focused = false
            var hovered = false
            source.interactions.collect { interaction ->
                when (interaction) {
                    is PressInteraction.Press -> presses++
                    is PressInteraction.Release, is PressInteraction.Cancel -> presses = maxOf(0, presses - 1)
                    is FocusInteraction.Focus -> focused = true
                    is FocusInteraction.Unfocus -> focused = false
                    is HoverInteraction.Enter -> hovered = true
                    is HoverInteraction.Exit -> hovered = false
                }
                val target = when {
                    presses > 0 -> PRESSED
                    focused -> FOCUSED
                    hovered -> HOVERED
                    else -> 0f
                }
                // A tap's shade is reached before it is let go; the letting go never holds up the next press.
                fading?.cancel()
                if (target > shade.value) shade.animateTo(target, tween(50)) else fading = launch { shade.animateTo(target, tween(220)) }
            }
        }
    }

    override fun ContentDrawScope.draw() {
        drawContent()
        if (shade.value > 0f) drawRect(ink, alpha = shade.value)
    }
}
