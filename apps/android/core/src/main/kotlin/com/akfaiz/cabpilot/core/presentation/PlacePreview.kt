package com.akfaiz.cabpilot.core.presentation

import com.akfaiz.cabpilot.core.domain.FoundPlace
import com.akfaiz.cabpilot.core.domain.FoundStop
import com.akfaiz.cabpilot.core.domain.PlaceKind
import com.akfaiz.cabpilot.core.domain.StopKind
import com.akfaiz.cabpilot.core.domain.Way
import com.akfaiz.cabpilot.core.domain.Whereabouts

/** What a previewed place is, which the screen puts into words. */
sealed interface PreviewSubject {
    /** A city, a company's depot in [city], or the dealer or landmark that [kind] says, near [city]. */
    data class Named(val name: String, val city: String?, val kind: PlaceKind? = null) : PreviewSubject

    /** A gas station, rest place, repair service or garage; [timeS] is how long CabPilot's route takes to get there. */
    data class Stop(val kind: StopKind, val timeS: Float) : PreviewSubject

    /** A point the driver pressed on the map. */
    data object Point : PreviewSubject
}

/** One place on the map the driver may lead to (world meters: x east, z south). */
data class PreviewItem(
    val x: Double,
    val z: Double,
    val subject: PreviewSubject,
    /** How far it is by road and by ferry; null until the PC has said, or when it cannot. */
    val way: Way? = null,
    /** The city nearest to the place and its country, once the PC has said; null until then, or when it cannot. */
    val near: Whereabouts? = null,
) {
    /** What to call the place as a destination; null for a bare point. */
    val label: String?
        get() = (subject as? PreviewSubject.Named)?.let { Display.placeLabel(it.name, it.city) }
}

/**
 * Places shown one at a time with a popup above the shown one, until the driver leads to one or closes it. A press
 * and a search result are one place; the nearest stops are several, in the order the PC gave. Stepping stops at the
 * ends instead of wrapping, so the last place is the last place.
 */
data class PlacePreview(val items: List<PreviewItem>, val index: Int = 0) {
    init {
        require(items.isNotEmpty()) { "A preview shows a place." }
        require(index in items.indices) { "The shown place is one of them." }
    }

    val current: PreviewItem get() = items[index]
    val hasPrevious: Boolean get() = index > 0
    val hasNext: Boolean get() = index < items.lastIndex

    /** This preview with [near] set on the place at ([x], [z]); unchanged when it is no longer one of them. */
    fun withNear(x: Double, z: Double, near: Whereabouts): PlacePreview = told(x, z) { it.copy(near = near) }

    /** This preview with [way] set on the place at ([x], [z]); unchanged when it is no longer one of them. */
    fun withWay(x: Double, z: Double, way: Way): PlacePreview = told(x, z) { it.copy(way = way) }

    private fun told(x: Double, z: Double, change: (PreviewItem) -> PreviewItem): PlacePreview {
        val at = items.indexOfFirst { it.x == x && it.z == z }
        if (at < 0) return this
        return copy(items = items.toMutableList().also { it[at] = change(it[at]) })
    }

    fun next(): PlacePreview = if (hasNext) copy(index = index + 1) else this

    fun previous(): PlacePreview = if (hasPrevious) copy(index = index - 1) else this

    companion object {
        /** A pressed point; the PC is still to say how far it is ([withWay]). */
        fun ofPoint(x: Double, z: Double) = PlacePreview(listOf(PreviewItem(x, z, PreviewSubject.Point)))

        fun ofPlace(place: FoundPlace) =
            PlacePreview(listOf(PreviewItem(place.x, place.z, PreviewSubject.Named(place.name, place.city, place.kind), place.way)))

        /** The stops as the PC ranked them; null when there are none, as a preview has to show something. */
        fun ofStops(kind: StopKind, stops: List<FoundStop>): PlacePreview? =
            stops.takeIf { it.isNotEmpty() }?.let {
                PlacePreview(it.map { stop -> PreviewItem(stop.x, stop.z, PreviewSubject.Stop(kind, stop.timeS), stop.way) })
            }
    }
}
