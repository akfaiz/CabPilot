package com.akfaiz.cabpilot.ui.components

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.BoxButton
import com.akfaiz.cabpilot.core.domain.ButtonGroup

/**
 * An [icon], with a letter [inside] it where it is a ring, and a [mark] of one character beside it that tells it from the others
 * with the same icon; alone, the mark is the picture.
 */
private class Picture(@param:DrawableRes val icon: Int?, val mark: String? = null, val inside: String? = null)

/** What a button of the button box works, as a picture as high as [size]. The size of the words on the device does not change it. */
@Composable
fun BoxButtonGlyph(button: BoxButton, color: Color, size: Dp) {
    val picture = picture(button)
    val word: @Composable (String?, Float) -> Unit = { text, share ->
        if (text != null) Text(text, style = dialText(size * share, FontWeight.Bold), color = color, maxLines = 1, softWrap = false)
    }
    // The name beside it says it all to a screen reader.
    val silent = Modifier.clearAndSetSemantics {}
    if (picture.icon == null) {
        Box(silent.height(size).widthIn(min = size), contentAlignment = Alignment.Center) { word(picture.mark, 0.85f) }
    } else {
        Row(silent, verticalAlignment = Alignment.CenterVertically) {
            Box(contentAlignment = Alignment.Center) {
                MapIcon(picture.icon, color, size)
                word(picture.inside, 0.42f)
            }
            word(picture.mark, 0.62f)
        }
    }
}

private fun picture(button: BoxButton): Picture = when (button) {
    BoxButton.ENGINE -> Picture(R.drawable.ic_power_settings_new)
    BoxButton.GEAR_UP -> Picture(R.drawable.ic_gear_up)
    BoxButton.GEAR_DOWN -> Picture(R.drawable.ic_gear_down)
    BoxButton.GEAR_NEUTRAL -> Picture(null, "N")
    BoxButton.GEAR_DRIVE -> Picture(null, "D")
    BoxButton.GEAR_REVERSE -> Picture(null, "R")
    BoxButton.TRANSMISSION_MODE -> Picture(R.drawable.ic_gear_mode)
    BoxButton.LIGHTS -> Picture(R.drawable.ic_low_beam)
    BoxButton.HIGH_BEAM -> Picture(R.drawable.ic_high_beam)
    BoxButton.FLASH_LIGHTS -> Picture(R.drawable.ic_flash_lights)
    BoxButton.LEFT_BLINKER -> Picture(R.drawable.ic_blinker_left)
    BoxButton.RIGHT_BLINKER -> Picture(R.drawable.ic_blinker_right)
    BoxButton.HAZARD_LIGHTS -> Picture(R.drawable.ic_warning)
    BoxButton.BEACON -> Picture(R.drawable.ic_beacon)
    BoxButton.CABIN_LIGHT -> Picture(R.drawable.ic_lightbulb)
    BoxButton.PARKING_BRAKE -> Picture(R.drawable.ic_parking_brake)
    BoxButton.ENGINE_BRAKE -> Picture(R.drawable.ic_brake_ring, inside = "E")
    BoxButton.ENGINE_BRAKE_TOGGLE -> Picture(R.drawable.ic_engine_brake_toggle)
    BoxButton.ENGINE_BRAKE_UP -> Picture(R.drawable.ic_brake_ring, "+", inside = "E")
    BoxButton.ENGINE_BRAKE_DOWN -> Picture(R.drawable.ic_brake_ring, "−", inside = "E")
    BoxButton.RETARDER_UP -> Picture(R.drawable.ic_brake_ring, "+", inside = "R")
    BoxButton.RETARDER_DOWN -> Picture(R.drawable.ic_brake_ring, "−", inside = "R")
    BoxButton.TRAILER_BRAKE -> Picture(R.drawable.ic_brake_ring, inside = "T")
    BoxButton.CRUISE -> Picture(R.drawable.ic_cruise)
    BoxButton.CRUISE_UP -> Picture(R.drawable.ic_cruise, "+")
    BoxButton.CRUISE_DOWN -> Picture(R.drawable.ic_cruise, "−")
    BoxButton.CRUISE_RESUME -> Picture(R.drawable.ic_resume)
    BoxButton.CRUISE_MODE -> Picture(R.drawable.ic_cruise_mode)
    BoxButton.LANE_ASSIST -> Picture(R.drawable.ic_road)
    BoxButton.EMERGENCY_BRAKE -> Picture(R.drawable.ic_minor_crash)
    BoxButton.DIFFERENTIAL_LOCK -> Picture(R.drawable.ic_differential_lock)
    BoxButton.LIFT_AXLE -> Picture(R.drawable.ic_lift_axle)
    BoxButton.TRAILER_LIFT_AXLE -> Picture(R.drawable.ic_lift_axle, "T")
    BoxButton.TRAILER -> Picture(R.drawable.ic_rv_hookup)
    BoxButton.FRONT_SUSPENSION_UP -> Picture(R.drawable.ic_front_suspension_up)
    BoxButton.FRONT_SUSPENSION_DOWN -> Picture(R.drawable.ic_front_suspension_down)
    BoxButton.REAR_SUSPENSION_UP -> Picture(R.drawable.ic_rear_suspension_up)
    BoxButton.REAR_SUSPENSION_DOWN -> Picture(R.drawable.ic_rear_suspension_down)
    BoxButton.TRAILER_SUSPENSION_UP -> Picture(R.drawable.ic_trailer_suspension_up)
    BoxButton.TRAILER_SUSPENSION_DOWN -> Picture(R.drawable.ic_trailer_suspension_down)
    BoxButton.SUSPENSION_RESET -> Picture(R.drawable.ic_level_suspension)
    BoxButton.HORN -> Picture(R.drawable.ic_horn)
    BoxButton.AIR_HORN -> Picture(R.drawable.ic_air_horn)
    BoxButton.WIPERS -> Picture(R.drawable.ic_wipers)
    BoxButton.WIPERS_BACK -> Picture(R.drawable.ic_wipers, "−")
    BoxButton.LEFT_WINDOW_OPEN -> Picture(R.drawable.ic_window_left_open)
    BoxButton.LEFT_WINDOW_CLOSE -> Picture(R.drawable.ic_window_left_close)
    BoxButton.RIGHT_WINDOW_OPEN -> Picture(R.drawable.ic_window_right_open)
    BoxButton.RIGHT_WINDOW_CLOSE -> Picture(R.drawable.ic_window_right_close)
    BoxButton.LEFT_SHADE_UP -> Picture(R.drawable.ic_left_shade_up)
    BoxButton.LEFT_SHADE_DOWN -> Picture(R.drawable.ic_left_shade_down)
    BoxButton.RIGHT_SHADE_UP -> Picture(R.drawable.ic_right_shade_up)
    BoxButton.RIGHT_SHADE_DOWN -> Picture(R.drawable.ic_right_shade_down)
    BoxButton.DOORS -> Picture(R.drawable.ic_door_open)
    BoxButton.DASHBOARD_DISPLAY -> Picture(R.drawable.ic_display_settings)
    BoxButton.DASHBOARD_MAP_ZOOM -> Picture(R.drawable.ic_zoom_in)
    BoxButton.TRIP_RESET -> Picture(R.drawable.ic_restart_alt)
    BoxButton.ACTIVATE -> Picture(R.drawable.ic_touch_app)
    BoxButton.RADIO_TOGGLE -> Picture(R.drawable.ic_radio)
    BoxButton.RADIO_NEXT -> Picture(R.drawable.ic_skip_next)
    BoxButton.RADIO_PREVIOUS -> Picture(R.drawable.ic_skip_previous)
    BoxButton.RADIO_VOLUME_UP -> Picture(R.drawable.ic_volume_louder)
    BoxButton.RADIO_VOLUME_DOWN -> Picture(R.drawable.ic_volume_down)
    BoxButton.CAMERA_1 -> Picture(R.drawable.ic_videocam, "1")
    BoxButton.CAMERA_2 -> Picture(R.drawable.ic_videocam, "2")
    BoxButton.CAMERA_3 -> Picture(R.drawable.ic_videocam, "3")
    BoxButton.CAMERA_4 -> Picture(R.drawable.ic_videocam, "4")
    BoxButton.CAMERA_5 -> Picture(R.drawable.ic_videocam, "5")
    BoxButton.CAMERA_6 -> Picture(R.drawable.ic_videocam, "6")
    BoxButton.CAMERA_7 -> Picture(R.drawable.ic_videocam, "7")
    BoxButton.CAMERA_8 -> Picture(R.drawable.ic_videocam, "8")
    BoxButton.CAMERA_NEXT -> Picture(R.drawable.ic_cameraswitch)
    BoxButton.QUICK_SAVE -> Picture(R.drawable.ic_save)
    BoxButton.SCREENSHOT -> Picture(R.drawable.ic_screenshot_monitor)
    BoxButton.PAUSE -> Picture(R.drawable.ic_pause)
    BoxButton.GAME_MAP -> Picture(R.drawable.ic_map)
    BoxButton.PHOTO_MODE -> Picture(R.drawable.ic_photo_camera)
    BoxButton.SERVICES -> Picture(R.drawable.ic_build)
    BoxButton.MIRRORS -> Picture(R.drawable.ic_mirror)
}

/** What the button is called, on the panel and in its editor. */
@StringRes
fun boxButtonName(button: BoxButton): Int = when (button) {
    BoxButton.ENGINE -> R.string.box_engine
    BoxButton.GEAR_UP -> R.string.box_gear_up
    BoxButton.GEAR_DOWN -> R.string.box_gear_down
    BoxButton.GEAR_NEUTRAL -> R.string.box_gear_neutral
    BoxButton.GEAR_DRIVE -> R.string.box_gear_drive
    BoxButton.GEAR_REVERSE -> R.string.box_gear_reverse
    BoxButton.TRANSMISSION_MODE -> R.string.box_transmission_mode
    BoxButton.LIGHTS -> R.string.box_lights
    BoxButton.HIGH_BEAM -> R.string.box_high_beam
    BoxButton.FLASH_LIGHTS -> R.string.box_flash_lights
    BoxButton.LEFT_BLINKER -> R.string.box_left_blinker
    BoxButton.RIGHT_BLINKER -> R.string.box_right_blinker
    BoxButton.HAZARD_LIGHTS -> R.string.box_hazard_lights
    BoxButton.BEACON -> R.string.box_beacon
    BoxButton.CABIN_LIGHT -> R.string.box_cabin_light
    BoxButton.PARKING_BRAKE -> R.string.box_parking_brake
    BoxButton.ENGINE_BRAKE -> R.string.box_engine_brake
    BoxButton.ENGINE_BRAKE_TOGGLE -> R.string.box_engine_brake_toggle
    BoxButton.ENGINE_BRAKE_UP -> R.string.box_engine_brake_up
    BoxButton.ENGINE_BRAKE_DOWN -> R.string.box_engine_brake_down
    BoxButton.RETARDER_UP -> R.string.box_retarder_up
    BoxButton.RETARDER_DOWN -> R.string.box_retarder_down
    BoxButton.TRAILER_BRAKE -> R.string.box_trailer_brake
    BoxButton.CRUISE -> R.string.box_cruise
    BoxButton.CRUISE_UP -> R.string.box_cruise_up
    BoxButton.CRUISE_DOWN -> R.string.box_cruise_down
    BoxButton.CRUISE_RESUME -> R.string.box_cruise_resume
    BoxButton.CRUISE_MODE -> R.string.box_cruise_mode
    BoxButton.LANE_ASSIST -> R.string.box_lane_assist
    BoxButton.EMERGENCY_BRAKE -> R.string.box_emergency_brake
    BoxButton.DIFFERENTIAL_LOCK -> R.string.box_differential_lock
    BoxButton.LIFT_AXLE -> R.string.box_lift_axle
    BoxButton.TRAILER_LIFT_AXLE -> R.string.box_trailer_lift_axle
    BoxButton.TRAILER -> R.string.box_trailer
    BoxButton.FRONT_SUSPENSION_UP -> R.string.box_front_suspension_up
    BoxButton.FRONT_SUSPENSION_DOWN -> R.string.box_front_suspension_down
    BoxButton.REAR_SUSPENSION_UP -> R.string.box_rear_suspension_up
    BoxButton.REAR_SUSPENSION_DOWN -> R.string.box_rear_suspension_down
    BoxButton.TRAILER_SUSPENSION_UP -> R.string.box_trailer_suspension_up
    BoxButton.TRAILER_SUSPENSION_DOWN -> R.string.box_trailer_suspension_down
    BoxButton.SUSPENSION_RESET -> R.string.box_suspension_reset
    BoxButton.HORN -> R.string.box_horn
    BoxButton.AIR_HORN -> R.string.box_air_horn
    BoxButton.WIPERS -> R.string.box_wipers
    BoxButton.WIPERS_BACK -> R.string.box_wipers_back
    BoxButton.LEFT_WINDOW_OPEN -> R.string.box_left_window_open
    BoxButton.LEFT_WINDOW_CLOSE -> R.string.box_left_window_close
    BoxButton.RIGHT_WINDOW_OPEN -> R.string.box_right_window_open
    BoxButton.RIGHT_WINDOW_CLOSE -> R.string.box_right_window_close
    BoxButton.LEFT_SHADE_UP -> R.string.box_left_shade_up
    BoxButton.LEFT_SHADE_DOWN -> R.string.box_left_shade_down
    BoxButton.RIGHT_SHADE_UP -> R.string.box_right_shade_up
    BoxButton.RIGHT_SHADE_DOWN -> R.string.box_right_shade_down
    BoxButton.DOORS -> R.string.box_doors
    BoxButton.DASHBOARD_DISPLAY -> R.string.box_dashboard_display
    BoxButton.DASHBOARD_MAP_ZOOM -> R.string.box_dashboard_map_zoom
    BoxButton.TRIP_RESET -> R.string.box_trip_reset
    BoxButton.ACTIVATE -> R.string.box_activate
    BoxButton.RADIO_TOGGLE -> R.string.box_radio_toggle
    BoxButton.RADIO_NEXT -> R.string.box_radio_next
    BoxButton.RADIO_PREVIOUS -> R.string.box_radio_previous
    BoxButton.RADIO_VOLUME_UP -> R.string.box_radio_volume_up
    BoxButton.RADIO_VOLUME_DOWN -> R.string.box_radio_volume_down
    BoxButton.CAMERA_1 -> R.string.box_camera_1
    BoxButton.CAMERA_2 -> R.string.box_camera_2
    BoxButton.CAMERA_3 -> R.string.box_camera_3
    BoxButton.CAMERA_4 -> R.string.box_camera_4
    BoxButton.CAMERA_5 -> R.string.box_camera_5
    BoxButton.CAMERA_6 -> R.string.box_camera_6
    BoxButton.CAMERA_7 -> R.string.box_camera_7
    BoxButton.CAMERA_8 -> R.string.box_camera_8
    BoxButton.CAMERA_NEXT -> R.string.box_camera_next
    BoxButton.QUICK_SAVE -> R.string.box_quick_save
    BoxButton.SCREENSHOT -> R.string.box_screenshot
    BoxButton.PAUSE -> R.string.box_pause
    BoxButton.GAME_MAP -> R.string.box_game_map
    BoxButton.PHOTO_MODE -> R.string.box_photo_mode
    BoxButton.SERVICES -> R.string.box_services
    BoxButton.MIRRORS -> R.string.box_mirrors
}

@StringRes
fun buttonGroupName(group: ButtonGroup): Int = when (group) {
    ButtonGroup.ENGINE -> R.string.button_group_engine
    ButtonGroup.LIGHTS -> R.string.button_group_lights
    ButtonGroup.BRAKES -> R.string.button_group_brakes
    ButtonGroup.CRUISE -> R.string.button_group_cruise
    ButtonGroup.AXLES -> R.string.button_group_axles
    ButtonGroup.CABIN -> R.string.button_group_cabin
    ButtonGroup.RADIO -> R.string.button_group_radio
    ButtonGroup.CAMERA -> R.string.button_group_camera
    ButtonGroup.GAME -> R.string.button_group_game
}
