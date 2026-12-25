package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.Serializable

/** What a button of the button box belongs to, in the order the editor lists them. */
enum class ButtonGroup { ENGINE, LIGHTS, BRAKES, CRUISE, AXLES, CABIN, RADIO, CAMERA, GAME }

/**
 * A button of the game that can be pressed from this device. The PC takes no other: [key] is its name on the wire and
 * on the disk, and `docs/protocol/fixtures/button-box.json` has the same list for the Rust side.
 */
enum class BoxButton(val group: ButtonGroup) {
    ENGINE(ButtonGroup.ENGINE),
    GEAR_UP(ButtonGroup.ENGINE),
    GEAR_DOWN(ButtonGroup.ENGINE),
    GEAR_NEUTRAL(ButtonGroup.ENGINE),
    GEAR_DRIVE(ButtonGroup.ENGINE),
    GEAR_REVERSE(ButtonGroup.ENGINE),
    TRANSMISSION_MODE(ButtonGroup.ENGINE),

    /** Off, the parking lights, the low beam, and off again. */
    LIGHTS(ButtonGroup.LIGHTS),
    HIGH_BEAM(ButtonGroup.LIGHTS),
    FLASH_LIGHTS(ButtonGroup.LIGHTS),
    LEFT_BLINKER(ButtonGroup.LIGHTS),
    RIGHT_BLINKER(ButtonGroup.LIGHTS),
    HAZARD_LIGHTS(ButtonGroup.LIGHTS),
    BEACON(ButtonGroup.LIGHTS),
    CABIN_LIGHT(ButtonGroup.LIGHTS),

    PARKING_BRAKE(ButtonGroup.BRAKES),

    /** Brakes for as long as it is held. */
    ENGINE_BRAKE(ButtonGroup.BRAKES),
    ENGINE_BRAKE_TOGGLE(ButtonGroup.BRAKES),
    ENGINE_BRAKE_UP(ButtonGroup.BRAKES),
    ENGINE_BRAKE_DOWN(ButtonGroup.BRAKES),
    RETARDER_UP(ButtonGroup.BRAKES),
    RETARDER_DOWN(ButtonGroup.BRAKES),
    TRAILER_BRAKE(ButtonGroup.BRAKES),

    CRUISE(ButtonGroup.CRUISE),
    CRUISE_UP(ButtonGroup.CRUISE),
    CRUISE_DOWN(ButtonGroup.CRUISE),
    CRUISE_RESUME(ButtonGroup.CRUISE),
    CRUISE_MODE(ButtonGroup.CRUISE),
    LANE_ASSIST(ButtonGroup.CRUISE),
    EMERGENCY_BRAKE(ButtonGroup.CRUISE),

    DIFFERENTIAL_LOCK(ButtonGroup.AXLES),
    LIFT_AXLE(ButtonGroup.AXLES),
    TRAILER_LIFT_AXLE(ButtonGroup.AXLES),
    TRAILER(ButtonGroup.AXLES),
    FRONT_SUSPENSION_UP(ButtonGroup.AXLES),
    FRONT_SUSPENSION_DOWN(ButtonGroup.AXLES),
    REAR_SUSPENSION_UP(ButtonGroup.AXLES),
    REAR_SUSPENSION_DOWN(ButtonGroup.AXLES),
    TRAILER_SUSPENSION_UP(ButtonGroup.AXLES),
    TRAILER_SUSPENSION_DOWN(ButtonGroup.AXLES),
    SUSPENSION_RESET(ButtonGroup.AXLES),

    HORN(ButtonGroup.CABIN),
    AIR_HORN(ButtonGroup.CABIN),
    WIPERS(ButtonGroup.CABIN),
    WIPERS_BACK(ButtonGroup.CABIN),
    LEFT_WINDOW_OPEN(ButtonGroup.CABIN),
    LEFT_WINDOW_CLOSE(ButtonGroup.CABIN),
    RIGHT_WINDOW_OPEN(ButtonGroup.CABIN),
    RIGHT_WINDOW_CLOSE(ButtonGroup.CABIN),
    LEFT_SHADE_UP(ButtonGroup.CABIN),
    LEFT_SHADE_DOWN(ButtonGroup.CABIN),
    RIGHT_SHADE_UP(ButtonGroup.CABIN),
    RIGHT_SHADE_DOWN(ButtonGroup.CABIN),
    DOORS(ButtonGroup.CABIN),
    DASHBOARD_DISPLAY(ButtonGroup.CABIN),
    DASHBOARD_MAP_ZOOM(ButtonGroup.CABIN),
    TRIP_RESET(ButtonGroup.CABIN),
    ACTIVATE(ButtonGroup.CABIN),

    RADIO_TOGGLE(ButtonGroup.RADIO),
    RADIO_NEXT(ButtonGroup.RADIO),
    RADIO_PREVIOUS(ButtonGroup.RADIO),
    RADIO_VOLUME_UP(ButtonGroup.RADIO),
    RADIO_VOLUME_DOWN(ButtonGroup.RADIO),

    CAMERA_1(ButtonGroup.CAMERA),
    CAMERA_2(ButtonGroup.CAMERA),
    CAMERA_3(ButtonGroup.CAMERA),
    CAMERA_4(ButtonGroup.CAMERA),
    CAMERA_5(ButtonGroup.CAMERA),
    CAMERA_6(ButtonGroup.CAMERA),
    CAMERA_7(ButtonGroup.CAMERA),
    CAMERA_8(ButtonGroup.CAMERA),
    CAMERA_NEXT(ButtonGroup.CAMERA),

    QUICK_SAVE(ButtonGroup.GAME),
    SCREENSHOT(ButtonGroup.GAME),
    PAUSE(ButtonGroup.GAME),
    GAME_MAP(ButtonGroup.GAME),
    PHOTO_MODE(ButtonGroup.GAME),
    SERVICES(ButtonGroup.GAME),
    MIRRORS(ButtonGroup.GAME),
    ;

    val key: String = name.lowercase()

    companion object {
        /** What the panel shows until the driver chooses: what is switched on the way, and mostly has a lamp to show it. */
        val Defaults: List<BoxButton> = listOf(
            LIGHTS, HIGH_BEAM, BEACON, WIPERS,
            LEFT_BLINKER, HAZARD_LIGHTS, RIGHT_BLINKER, ENGINE_BRAKE,
            PARKING_BRAKE, DIFFERENTIAL_LOCK, TRAILER, HORN,
        )

        /** The buttons named in [keys], in that order; one that is not known or named again is left out, so a damaged preference never breaks the app. */
        fun fromKeys(keys: String?): List<BoxButton> =
            keys.orEmpty().split(',').mapNotNull { key -> entries.firstOrNull { it.key == key } }.distinct()

        fun toKeys(buttons: List<BoxButton>): String = buttons.joinToString(",") { it.key }
    }
}

/** What a finger does to a button. [HOLD] only says that it is still down: the PC lets go of a button it hears nothing of. */
enum class ButtonAction(val wire: String) { PRESS("press"), HOLD("hold"), RELEASE("release") }

/** The one message a device sends on the stream. */
@Serializable
data class ControlsInput(val type: String, val button: String, val action: String) {
    constructor(button: BoxButton, action: ButtonAction) : this(TYPE, button.key, action.wire)

    companion object {
        const val TYPE = "controls.input"
    }
}

/** Whether the PC can press buttons in the game now, and why not. */
enum class ControlsState(val wire: String) {
    READY("ready"),

    /** Switched off in the settings of the PC. */
    OFF("off"),
    NO_GAME("no_game"),

    /** The plugin in the game is from before there was a button box. */
    PLUGIN_OUTDATED("plugin_outdated"),

    /** The game takes no presses now, as in its menus. */
    INACTIVE("inactive"),
    UNKNOWN("unknown"),
    ;

    companion object {
        fun fromWire(wire: String): ControlsState = entries.firstOrNull { it.wire == wire } ?: UNKNOWN
    }
}
