//! The telemetry payload published by the plugin.
//!
//! [`TelemetryFrame`] is plain data with no padding, no pointers and no
//! Rust-owned allocations. Every field is a fixed-width number whose every bit
//! pattern is valid, so the frame can be copied word by word through shared
//! memory. Values are in SDK units (m/s, liters, km, turns); conversion to the
//! public wire contract happens in the reader, not here.
//!
//! A channel the game did not provide is *absent*, not zero: its bit in
//! [`TelemetryFrame::valid`] is clear and the numeric field must be ignored.

use core::mem::size_of;

use crate::channels::{Channels, TRAILERS, Trailer};

/// Number of 64-bit words in the payload.
pub const FRAME_WORDS: usize = 70;

/// Bits of [`TelemetryFrame::valid`], one per channel group.
pub mod valid {
    /// Position (`x`, `y`, `z`) and heading.
    pub const POSE: u64 = 1 << 0;
    pub const SPEED: u64 = 1 << 1;
    pub const ENGINE_RPM: u64 = 1 << 2;
    pub const ENGINE_GEAR: u64 = 1 << 3;
    pub const CRUISE_CONTROL: u64 = 1 << 4;
    pub const FUEL: u64 = 1 << 5;
    pub const ODOMETER: u64 = 1 << 6;
    pub const NAV_DISTANCE: u64 = 1 << 7;
    pub const NAV_TIME: u64 = 1 << 8;
    pub const NAV_SPEED_LIMIT: u64 = 1 << 9;
    /// [`TelemetryFrame::job`] is meaningful: the game has sent its job
    /// configuration. A token of zero in it means the job has no such place.
    pub const JOB: u64 = 1 << 10;
    pub const FUEL_CAPACITY: u64 = 1 << 11;
    pub const FUEL_RANGE: u64 = 1 << 12;
    /// [`flag::FUEL_WARNING`](super::flag::FUEL_WARNING) is meaningful.
    pub const FUEL_WARNING: u64 = 1 << 13;
    pub const REST_STOP: u64 = 1 << 14;
}

/// Bits of [`TelemetryFrame::flags`], one per boolean channel. A bit counts
/// only when its channel's [`valid`] bit is set.
pub mod flag {
    pub const FUEL_WARNING: u64 = 1 << 0;
}

/// Indices into [`TelemetryFrame::job`].
pub mod job {
    pub const DESTINATION_CITY: usize = 0;
    pub const DESTINATION_COMPANY: usize = 1;
    pub const SOURCE_CITY: usize = 2;
    pub const SOURCE_COMPANY: usize = 3;

    /// The game's name token for `name` (base 38, first character in the
    /// lowest digit, `0-9a-z_`, at most 12 characters), or 0 when the name has
    /// none. The same packing as `scs_map::string_to_token`, which map items
    /// use; the plugin cannot depend on that crate.
    pub fn token(name: &str) -> u64 {
        if name.is_empty() || name.chars().count() > 12 {
            return 0;
        }
        let (mut token, mut scale) = (0_u64, 1_u64);
        for c in name.chars() {
            let digit = match c.to_ascii_lowercase() {
                d @ '0'..='9' => u64::from(d) - u64::from('0') + 1,
                l @ 'a'..='z' => u64::from(l) - u64::from('a') + 11,
                '_' => 37,
                _ => return 0,
            };
            token += digit * scale;
            scale *= 38;
        }
        token
    }

    /// The name a token stands for, or `None` for zero (no place) and for a
    /// token with a digit no name can make.
    pub fn text(mut token: u64) -> Option<String> {
        if token == 0 {
            return None;
        }
        let mut out = String::new();
        while token != 0 {
            let digit = (token % 38) as u8;
            token /= 38;
            out.push(match digit {
                1..=10 => char::from(b'0' + digit - 1),
                11..=36 => char::from(b'a' + digit - 11),
                37 => '_',
                _ => return None,
            });
        }
        Some(out)
    }
}

/// Values of [`TelemetryFrame::game_state`].
pub mod game_state {
    /// No `started` or `paused` event seen yet.
    pub const UNKNOWN: u32 = 0;
    /// The player is driving.
    pub const DRIVING: u32 = 1;
    /// The game is paused (menu, loading); the plugin keeps publishing frames.
    pub const PAUSED: u32 = 2;
}

/// Values of [`TelemetryFrame::game_kind`].
pub mod game_kind {
    pub const UNKNOWN: u32 = 0;
    pub const ETS2: u32 = 1;
    pub const ATS: u32 = 2;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TelemetryFrame {
    /// Which channel groups carry a value. See [`valid`].
    pub valid: u64,
    /// Boolean channels (warnings). See [`flag`].
    pub flags: u64,
    pub game_state: u32,
    pub game_kind: u32,
    /// World space: X east, Y up, Z south.
    pub position_x: f64,
    pub position_y: f64,
    pub position_z: f64,
    /// Turns in `0..1`, counterclockwise from north (0.25 is west).
    pub heading_turns: f32,
    /// Meters per second, negative when reversing.
    pub speed_mps: f32,
    pub engine_rpm: f32,
    /// `>0` forward, `0` neutral, `<0` reverse.
    pub engine_gear: i32,
    /// Meters per second; zero when cruise control is off.
    pub cruise_control_mps: f32,
    pub fuel_liters: f32,
    pub odometer_km: f32,
    pub nav_distance_m: f32,
    pub nav_time_s: f32,
    pub nav_speed_limit_mps: f32,
    /// The current job's places as the game's name tokens (base 38, up to 12
    /// characters; see `scs-map`'s token module): destination city,
    /// destination company, source city, source company. Zero is no place.
    /// Valid only with [`valid::JOB`].
    pub job: [u64; 4],
    /// Liters the tank holds, from the truck configuration.
    pub fuel_capacity_liters: f32,
    pub fuel_range_km: f32,
    /// In-game minutes until the driver has to rest.
    pub rest_stop_minutes: i32,
    /// Keeps the struct free of padding; zero.
    pub reserved: u32,
    /// The channels without a field of their own.
    pub channels: Channels,
    pub trailers: [Trailer; TRAILERS],
}

const _: () = assert!(size_of::<TelemetryFrame>() == FRAME_WORDS * 8);
const _: () = assert!(align_of_frame() == 8);

const fn align_of_frame() -> usize {
    core::mem::align_of::<TelemetryFrame>()
}

impl TelemetryFrame {
    pub const SIZE: usize = size_of::<TelemetryFrame>();

    /// Whether `bits` (see [`valid`]) are all present.
    pub fn has(&self, bits: u64) -> bool {
        self.valid & bits == bits
    }

    /// Serialize to words for the shared region.
    pub fn to_words(&self) -> [u64; FRAME_WORDS] {
        let mut words = [0u64; FRAME_WORDS];
        // SAFETY: `TelemetryFrame` is `repr(C)`, 8-byte aligned, exactly
        // `FRAME_WORDS * 8` bytes (asserted above) and padding-free (tests pin
        // every offset), so all source bytes are initialized. The destination
        // is a distinct, equally sized array.
        unsafe {
            core::ptr::copy_nonoverlapping(
                (self as *const Self).cast::<u8>(),
                words.as_mut_ptr().cast::<u8>(),
                Self::SIZE,
            );
        }
        words
    }

    /// Deserialize from words read out of the shared region.
    pub fn from_words(words: &[u64; FRAME_WORDS]) -> Self {
        let mut frame = Self::default();
        // SAFETY: the destination is a valid `TelemetryFrame`; every field is
        // an integer or float for which every bit pattern is a valid value, so
        // arbitrary bytes from shared memory cannot create an invalid frame.
        unsafe {
            core::ptr::copy_nonoverlapping(
                words.as_ptr().cast::<u8>(),
                (&mut frame as *mut Self).cast::<u8>(),
                Self::SIZE,
            );
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn layout_is_stable_and_padding_free() {
        assert_eq!(TelemetryFrame::SIZE, 560);
        assert_eq!(offset_of!(TelemetryFrame, valid), 0);
        assert_eq!(offset_of!(TelemetryFrame, flags), 8);
        assert_eq!(offset_of!(TelemetryFrame, game_state), 16);
        assert_eq!(offset_of!(TelemetryFrame, position_x), 24);
        assert_eq!(offset_of!(TelemetryFrame, heading_turns), 48);
        assert_eq!(offset_of!(TelemetryFrame, speed_mps), 52);
        assert_eq!(offset_of!(TelemetryFrame, engine_gear), 60);
        assert_eq!(offset_of!(TelemetryFrame, cruise_control_mps), 64);
        assert_eq!(offset_of!(TelemetryFrame, nav_speed_limit_mps), 84);
        assert_eq!(offset_of!(TelemetryFrame, job), 88);
        assert_eq!(offset_of!(TelemetryFrame, fuel_capacity_liters), 120);
        assert_eq!(offset_of!(TelemetryFrame, fuel_range_km), 124);
        assert_eq!(offset_of!(TelemetryFrame, rest_stop_minutes), 128);
        assert_eq!(offset_of!(TelemetryFrame, reserved), 132);
        assert_eq!(offset_of!(TelemetryFrame, channels), 136);
        assert_eq!(offset_of!(TelemetryFrame, trailers), 360);
        // Last field ends exactly at the end of the struct: no tail padding.
        assert_eq!(360 + TRAILERS * 20, TelemetryFrame::SIZE);
    }

    #[test]
    fn default_frame_has_no_valid_channels() {
        let frame = TelemetryFrame::default();
        assert_eq!(frame.valid, 0);
        assert!(!frame.has(valid::SPEED));
    }

    #[test]
    fn words_round_trip() {
        let frame = TelemetryFrame {
            valid: valid::POSE | valid::SPEED,
            game_state: game_state::DRIVING,
            game_kind: game_kind::ETS2,
            position_x: -1234.5,
            position_z: 99.25,
            heading_turns: 0.75,
            speed_mps: 22.5,
            engine_gear: -1,
            job: [1, 2, 3, u64::MAX],
            ..TelemetryFrame::default()
        };
        assert_eq!(TelemetryFrame::from_words(&frame.to_words()), frame);
    }

    #[test]
    fn job_tokens_match_the_maps_packing() {
        assert_eq!(job::token("a"), 11);
        assert_eq!(job::token("ab"), 11 + 12 * 38);
        assert_eq!(job::token("Share_02"), job::token("share_02"));
        assert_eq!(job::token(""), 0);
        assert_eq!(job::token("thirteen_char"), 0);
        assert_eq!(job::token("has space"), 0);
        assert_ne!(job::token("zzzzzzzzzzzz"), 0);
        for name in ["lyon", "tradeaux", "a_b_9", "zzzzzzzzzzzz"] {
            assert_eq!(job::text(job::token(name)).as_deref(), Some(name));
        }
        assert_eq!(job::text(0), None);
        assert_eq!(
            job::text(11 + 38 * 38),
            None,
            "a zero digit inside is no name"
        );
    }

    #[test]
    fn has_requires_every_requested_bit() {
        let frame = TelemetryFrame {
            valid: valid::SPEED,
            ..TelemetryFrame::default()
        };
        assert!(frame.has(valid::SPEED));
        assert!(!frame.has(valid::SPEED | valid::ENGINE_RPM));
    }
}
