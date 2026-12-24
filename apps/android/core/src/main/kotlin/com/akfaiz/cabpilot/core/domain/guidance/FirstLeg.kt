package com.akfaiz.cabpilot.core.domain.guidance

import com.akfaiz.cabpilot.core.domain.RouteUpdate
import kotlin.math.hypot

/**
 * The route as far as its first stop on the way, or all of it when there is none. The way on from a stop can come back
 * over the road that led to it, and a truck is only on the part before the stop.
 */
fun RouteUpdate.toFirstVia(): RouteUpdate {
    val end = vias.firstOrNull()?.point ?: return this
    if (end < 1 || end >= line.size / 2) return this
    var whole = 0.0
    var part = 0.0
    for (i in 1 until line.size / 2) {
        whole += hypot((line[2 * i] - line[2 * i - 2]).toDouble(), (line[2 * i + 1] - line[2 * i - 1]).toDouble())
        if (i == end) part = whole
    }
    val share = if (whole > 0) (part / whole).toFloat() else 1f
    return copy(
        line = line.subList(0, 2 * (end + 1)),
        lengthM = lengthM?.times(share),
        timeS = timeS?.times(share),
        ferryLengthM = null,
        trainLengthM = null,
        stretches = stretches.filter { it.lastPoint <= end },
        forks = forks.filter { it.point < end },
        lights = lights.filter { it <= end },
        lanes = lanes.filter { it.point < end },
        vias = emptyList(),
    )
}
