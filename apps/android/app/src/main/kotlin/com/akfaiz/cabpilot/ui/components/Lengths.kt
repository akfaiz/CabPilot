package com.akfaiz.cabpilot.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.WayLength
import com.akfaiz.cabpilot.core.presentation.length
import com.akfaiz.cabpilot.core.presentation.distance
import com.akfaiz.cabpilot.core.presentation.duration

@Composable
internal fun distanceWords(meters: Float): String {
    val units = LocalUnits.current
    val text = Display.distance(meters, units)
    return stringResource(if (text.long) units.longDistance else units.shortDistance, text.value)
}

/**
 * How far it is, the road, the ferries and the trains each with its own figure: never two as one. Where there is only
 * road, and where it is [brief], the road's figure stands without its name.
 */
@Composable
internal fun wayWords(way: WayLength, brief: Boolean = false): String {
    val road = distanceWords(way.roadM)
    val lines = listOf(
        way.ferryM to R.string.nav_part_ferry,
        way.trainM to R.string.nav_part_train,
        way.crossingM to R.string.nav_part_crossing,
    ).filter { (meters, _) -> meters > 0f }.map { (meters, words) -> stringResource(words, distanceWords(meters)) }
    val first = if (lines.isEmpty() || brief) road else stringResource(R.string.nav_part_road, road)
    return lines.fold(first) { all, next -> stringResource(R.string.nav_parts, all, next) }
}

/** As [wayWords], for a place the truck is not led to yet: that it is by road is said there too. */
@Composable
internal fun farWords(way: Way): String =
    if (way.length.crosses) wayWords(way.length) else stringResource(R.string.nav_by_road, distanceWords(way.roadM))

@Composable
internal fun durationWords(seconds: Float): String {
    val text = Display.duration(seconds)
    return if (text.hours > 0) stringResource(R.string.nav_time_h_min, text.hours, text.minutes) else stringResource(R.string.nav_time_min, text.minutes)
}
