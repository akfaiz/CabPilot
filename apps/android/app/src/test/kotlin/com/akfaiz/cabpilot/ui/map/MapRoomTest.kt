package com.akfaiz.cabpilot.ui.map

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.core.domain.LonLat
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** How the map screen shares its room, at one pixel to a dp. */
class MapRoomTest {
    private val tablet = IntSize(1280, 800)
    private val phone = IntSize(400, 800)
    private val smallPhone = IntSize(360, 640)
    private val phoneOnItsSide = IntSize(800, 400)

    private fun room(
        screen: IntSize,
        side: SidePanel? = null,
        dashboard: Boolean = false,
        fontScale: Float = 1f,
        places: HudPlaces.() -> Unit = {},
    ) = MapRoom(Density(1f, fontScale), screen, dashboard, minimal = false, side, HudPlaces().apply(places))

    /** The dials in the left corner and the arrival in the right one, with a free middle. */
    private val corners: HudPlaces.() -> Unit = {
        gaugesTop = 600
        gaugesRight = 300
        cardsTop = 650
        cardsLeft = 900
        topCards = 200
    }

    /** One stack of cards at the bottom of a phone. */
    private val stack: HudPlaces.() -> Unit = {
        gaugesTop = 600
        gaugesRight = 390
        cardsTop = 500
        topCards = 100
    }

    @Test
    fun the_truck_sits_as_low_as_the_dials_where_the_middle_is_free() {
        val room = room(tablet, places = corners)
        assertEquals(0, room.truckBottomInset)
        assertEquals(0, room.truckTopInset)
    }

    @Test
    fun the_truck_keeps_clear_of_the_cards_across_a_narrow_screen() {
        val room = room(phone, places = stack)
        assertEquals("from the highest card down, and the margin", 800 - 500 + 12, room.truckBottomInset)
        assertEquals(100, room.truckTopInset)
    }

    @Test
    fun nothing_is_covered_before_the_cards_have_a_place() {
        assertEquals(0, room(phone).truckBottomInset)
        assertEquals(0, room(phone).panelInset)
    }

    @Test
    fun on_the_dashboard_only_what_covers_its_own_map_counts() {
        val places: HudPlaces.() -> Unit = {
            stack()
            mapCover = MapCover(top = 30, bottom = 70)
        }
        val room = room(tablet, dashboard = true, places = places)
        assertEquals(70, room.truckBottomInset)
        assertEquals(30, room.truckTopInset)
        assertEquals(0, room.truckLeftInset)
    }

    @Test
    fun beside_the_road_signs_on_the_map_stand_the_truck_a_place_and_the_details() {
        val places: HudPlaces.() -> Unit = {
            mapSlot = Rect(400f, 100f, 1200f, 600f)
            mapCover = MapCover(left = 300)
        }
        val room = room(tablet, dashboard = true, places = places)
        assertEquals(300, room.truckLeftInset)
        assertEquals(300, room.focus(1, LonLat(0.0, 0.0), stepper = false).leftInsetPx)
        assertEquals("in the middle of what the signs leave", 700 + 500 / 2 + DetailCardWidth.value.toInt() / 2, room.detailRight())
    }

    @Test
    fun the_search_stands_beside_the_map_on_a_wide_screen_and_over_it_on_a_phone() {
        val wide = room(tablet, SidePanel.SEARCH)
        assertTrue(wide.besidePanel)
        assertEquals((NavigationPanelWidth + 12.dp).value.toInt(), wide.panelInset)
        val narrow = room(phone, SidePanel.SEARCH)
        assertTrue(narrow.sideOpen)
        assertFalse(narrow.besidePanel)
        assertFalse("it gives way to what is picked in it", narrow.panelStays)
        assertEquals(0, narrow.panelInset)
    }

    @Test
    fun the_buttons_stand_under_an_upright_screen_and_over_half_of_one_on_its_side() {
        val upright = room(phone, SidePanel.BUTTONS)
        assertTrue(upright.buttonsBelow)
        assertFalse(upright.sideOpen)
        val onItsSide = room(phoneOnItsSide, SidePanel.BUTTONS)
        assertFalse(onItsSide.buttonsBelow)
        assertTrue(onItsSide.buttonsOver)
        assertTrue("the truck keeps its half", onItsSide.buttonsOverWidth <= 400.dp)
    }

    @Test
    fun the_dashboard_stands_as_on_its_side_in_an_upright_window_too() {
        val buttons = room(phone, SidePanel.BUTTONS, dashboard = true)
        assertFalse(buttons.buttonsBelow)
        assertTrue(buttons.sideOpen)
        assertTrue(buttons.panelStays)
    }

    @Test
    fun a_place_leaves_room_for_its_popup_under_the_turn_but_never_goes_under_the_cards() {
        val at = LonLat(1.0, 2.0)
        val room = room(phone, places = stack)
        val single = room.focus(3, at, stepper = false)
        assertEquals(3, single.tick)
        assertEquals(312, single.bottomInsetPx)
        assertEquals("the turn, then the popup", 100 + 146 + 66, single.highestPx)
        assertEquals("a row more to step between places", single.highestPx + 60, room.focus(3, at, stepper = true).highestPx)
        val crowded = room(phone, places = { stack(); topCards = 400 })
        assertEquals("clear of the cards", 500 - 24, crowded.focus(3, at, stepper = false).highestPx)
    }

    @Test
    fun what_floats_is_small_on_an_upright_phone_whatever_it_shows() {
        assertTrue(room(phone).small)
        assertTrue(room(phone, dashboard = true).small)
        assertFalse(room(phoneOnItsSide).small)
        assertFalse(room(tablet).small)
        assertFalse(room(tablet, dashboard = true).small)
    }

    @Test
    fun the_popup_leaves_the_small_buttons_their_column_where_it_stays_wide_enough() {
        assertEquals("the margin, and the button up to the end of its face", (12 + 48 - 5).dp, room(phone).popupClear)
        assertEquals(0.dp, room(smallPhone).popupClear)
        assertEquals(0.dp, room(tablet).popupClear)
    }

    @Test
    fun the_maps_own_buttons_go_to_the_top_where_they_would_lie_over_what_is_said() {
        assertTrue(HudFit(336.dp, 590.dp, room(smallPhone, fontScale = 2f)).sideOnTop)
        assertFalse("high enough for them under the turn", HudFit(336.dp, 800.dp, room(IntSize(360, 850), fontScale = 2f)).sideOnTop)
        assertFalse("beside the turn", HudFit(336.dp, 590.dp, room(smallPhone)).sideOnTop)
        assertFalse("too narrow for two groups in a row", HudFit(276.dp, 590.dp, room(IntSize(300, 640), fontScale = 2f)).sideOnTop)
    }

    @Test
    fun large_text_moves_the_buttons_to_a_row_of_their_own_and_a_low_screen_says_less() {
        val normal = room(phone)
        assertFalse(HudFit(376.dp, 750.dp, normal).stackTop)
        assertFalse("small buttons leave the turn its room", HudFit(376.dp, 750.dp, room(phone, fontScale = 2f)).stackTop)
        assertFalse(HudFit(336.dp, 590.dp, room(smallPhone)).stackTop)
        assertTrue(HudFit(336.dp, 590.dp, room(smallPhone, fontScale = 2f)).stackTop)
        assertFalse(HudFit(376.dp, 750.dp, normal).short)
        assertTrue(HudFit(776.dp, 340.dp, room(phoneOnItsSide)).short)
        assertTrue(HudFit(776.dp, 340.dp, room(phoneOnItsSide)).lowMap)
    }
}
