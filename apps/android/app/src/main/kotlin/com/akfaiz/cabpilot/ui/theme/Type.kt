package com.akfaiz.cabpilot.ui.theme

import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import com.akfaiz.cabpilot.R

/** Inter (SIL OFL 1.1, assets/fonts): one variable file, read at each weight the app uses. */
@OptIn(ExperimentalTextApi::class)
private val Inter = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(R.font.inter, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))
    },
)

private fun inter(size: Int, line: Int, weight: FontWeight) =
    TextStyle(fontFamily = Inter, fontSize = size.sp, lineHeight = line.sp, fontWeight = weight)

/** The app's few text sizes, set in Inter. */
object CabType {
    /** What a screen is called, or asks. */
    val screen = inter(28, 34, FontWeight.Bold)

    /** The head of a card, a panel or a dialog. */
    val title = inter(20, 26, FontWeight.SemiBold)

    /** The first line of a row. */
    val heading = inter(16, 22, FontWeight.SemiBold)
    val body = inter(16, 24, FontWeight.Normal)

    /** What explains the line above it. */
    val note = inter(14, 20, FontWeight.Normal)

    /** The words on a button. */
    val label = inter(15, 20, FontWeight.SemiBold)

    /** The smallest: over a field, on a pill. */
    val caption = inter(13, 18, FontWeight.Medium)
}

/** Digits of one width, so a speed that changes every moment doesn't make its neighbors shift. */
val TabularNumbers = TextStyle(fontFamily = Inter, fontFeatureSettings = "tnum")
