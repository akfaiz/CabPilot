//! How the preview colors and sizes what it draws: the tablet's style
//! (`apps/android/app/src/main/assets/styles/{light,dark}.json`) as numbers, so
//! the preview looks like the map on the tablet. The colors are data colors of
//! that style, not theme colors: a map keeps its own palette whatever the
//! window's accent is, and follows the window only in being light or dark.
//!
//! Sizes are in logical pixels at a zoom of the viewport (the style's zoom).

use map_tiles::MAX_ROAD_RISE;

use super::scene::{AreaKind, IconKind, RoadKind};

/// One look of the map, as 0xRRGGBB.
#[derive(Debug)]
pub struct MapStyle {
    /// The sea: the style's background.
    pub background: u32,
    /// The land from zoom 10, under the elevation bands.
    pub land: u32,
    pub coast: u32,
    prefab: [u32; 4],
    pub building: u32,
    pub route: u32,
    pub road_casing: u32,
    pub road: u32,
    /// Roads seen from afar, where they have no casing to stand out by.
    pub road_far: u32,
    /// The ground by height: (meters, color).
    contours: [(f32, u32); 10],
    /// How opaque the bands are at zoom 6, 9, 11 and 14 (the style's stops).
    contour_opacity: [f32; 4],
    pub place_text: u32,
    pub country_text: u32,
    /// Around the words, so they read over roads.
    pub halo: u32,
    /// The names of ferry and train lines.
    pub route_text: u32,
    /// A road where it passes under another, and where it passes over one.
    sunk: u32,
    raised: u32,
}

pub const LIGHT: MapStyle = MapStyle {
    background: 0xc9dfee,
    land: 0xe9efe1,
    coast: 0x7f9fb6,
    prefab: [0xdbe6ee, 0xcddce7, 0xd2e6dd, 0xe0eaf1],
    building: 0xd3dfe8,
    route: 0x6f9ab5,
    road_casing: 0x90a2ae,
    road: 0xffffff,
    road_far: 0x7f97a8,
    contours: [
        (-75.0, 0xb0d9c6),
        (0.0, 0xc4e3c5),
        (20.0, 0xd3e8c1),
        (40.0, 0xe2ecbd),
        (65.0, 0xece8b8),
        (95.0, 0xe8d9ab),
        (135.0, 0xdac49b),
        (190.0, 0xc9ab8c),
        (280.0, 0xb99c88),
        (400.0, 0xc9bab0),
    ],
    contour_opacity: [0.85, 0.75, 0.7, 0.55],
    place_text: 0x1b2a37,
    country_text: 0x4d6a80,
    halo: 0xe8edf0,
    route_text: 0x3f6784,
    sunk: 0xc8d5db,
    raised: 0xffffff,
};

pub const DARK: MapStyle = MapStyle {
    background: 0x0a1621,
    land: 0x192d29,
    coast: 0x4d7088,
    prefab: [0x14293c, 0x0f2233, 0x10302c, 0x122638],
    building: 0x1b3248,
    route: 0x4f86a8,
    road_casing: 0x5c768e,
    road: 0x3a5066,
    road_far: 0x7790a5,
    contours: [
        (-75.0, 0x10312e),
        (0.0, 0x163e30),
        (20.0, 0x22472d),
        (40.0, 0x344e2c),
        (65.0, 0x48522c),
        (95.0, 0x574f2d),
        (135.0, 0x5e4a2e),
        (190.0, 0x634832),
        (280.0, 0x6a5042),
        (400.0, 0x77655c),
    ],
    contour_opacity: [0.8, 0.7, 0.65, 0.5],
    place_text: 0xe6edf3,
    country_text: 0x7e9db5,
    halo: 0x0d1c2a,
    route_text: 0x8db6d0,
    sunk: 0x243644,
    raised: 0x4d6985,
};

impl MapStyle {
    #[must_use]
    pub fn for_mode(dark: bool) -> &'static Self {
        if dark { &DARK } else { &LIGHT }
    }

    #[must_use]
    pub fn prefab_color(&self, kind: AreaKind) -> u32 {
        match kind {
            AreaKind::Light => self.prefab[0],
            AreaKind::Dark => self.prefab[1],
            AreaKind::Green => self.prefab[2],
            AreaKind::Other => self.prefab[3],
        }
    }

    /// The color of a road near a crossing, by its rise there: its own at 0, and up to
    /// [`MAX_ROAD_RISE`] more like that of a road over another, or under one.
    #[must_use]
    pub fn road_shade(&self, rise: i8) -> u32 {
        let end = if rise < 0 { self.sunk } else { self.raised };
        let part = (f32::from(rise) / f32::from(MAX_ROAD_RISE)).abs().min(1.0);
        mix(self.road, end, part)
    }

    /// How opaque the elevation bands are: less as the zoom grows and the roads need
    /// the eye.
    #[must_use]
    pub fn contour_opacity(&self, zoom: f32) -> f32 {
        let [far, mid, near, nearest] = self.contour_opacity;
        let stops = [(6.0, far), (9.0, mid), (11.0, near), (14.0, nearest)];
        interpolate(&stops, zoom, 1.0)
    }

    /// How opaque the flat land is: it fades in between zoom 10 and 11.
    #[must_use]
    pub fn land_opacity(zoom: f32) -> f32 {
        interpolate(&[(10.0, 0.0), (11.0, 1.0)], zoom, 1.0)
    }

    /// The color of ground at `meters` above the sea, between the style's stops.
    #[must_use]
    pub fn contour_color(&self, meters: i32) -> u32 {
        let at = meters as f32;
        let stops = &self.contours;
        if at <= stops[0].0 {
            return stops[0].1;
        }
        for pair in stops.windows(2) {
            let ((low, from), (high, to)) = (pair[0], pair[1]);
            if at <= high {
                return mix(from, to, (at - low) / (high - low));
            }
        }
        stops[stops.len() - 1].1
    }
}

/// `from` and `to` blended: `share` 0 is `from`, 1 is `to`.
fn mix(from: u32, to: u32, share: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xff) as f32;
        let b = ((to >> shift) & 0xff) as f32;
        (a + (b - a) * share).round().clamp(0.0, 255.0) as u32
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

/// A value that changes with zoom through the given (zoom, value) stops,
/// growing by a factor of `base` per zoom level between them (1 is a straight line).
fn interpolate(stops: &[(f32, f32)], zoom: f32, base: f32) -> f32 {
    let (first, last) = (stops[0], stops[stops.len() - 1]);
    if zoom <= first.0 {
        return first.1;
    }
    if zoom >= last.0 {
        return last.1;
    }
    for pair in stops.windows(2) {
        let ((z0, v0), (z1, v1)) = (pair[0], pair[1]);
        if zoom <= z1 {
            let span = z1 - z0;
            let along = zoom - z0;
            let share = if (base - 1.0).abs() < 1e-6 {
                along / span
            } else {
                (base.powf(along) - 1.0) / (base.powf(span) - 1.0)
            };
            return v0 + (v1 - v0) * share;
        }
    }
    last.1
}

/// How wide a road is, for the style's exponential widths.
#[must_use]
pub fn road_width(kind: RoadKind, zoom: f32) -> f32 {
    const LOCAL: &[(f32, f32)] = &[
        (6.0, 0.6),
        (10.0, 1.0),
        (12.0, 1.6),
        (14.0, 1.8),
        (16.0, 5.024),
        (18.0, 20.096),
        (22.0, 321.536),
    ];
    const JUNCTION: &[(f32, f32)] = &[
        (6.0, 0.8),
        (10.0, 1.4),
        (12.0, 2.2),
        (14.0, 2.4),
        (16.0, 5.86),
        (18.0, 23.44),
        (22.0, 375.04),
    ];
    const MAIN: &[(f32, f32)] = &[
        (6.0, 0.8),
        (10.0, 1.4),
        (12.0, 2.2),
        (14.0, 2.8),
        (16.0, 7.536),
        (18.0, 30.144),
        (22.0, 482.304),
    ];
    const MOTORWAY: &[(f32, f32)] = &[
        (6.0, 1.0),
        (10.0, 1.8),
        (12.0, 2.8),
        (14.0, 3.4),
        (16.0, 10.884),
        (18.0, 43.536),
        (22.0, 696.576),
    ];
    let stops = match kind {
        RoadKind::Local => LOCAL,
        RoadKind::Junction => JUNCTION,
        RoadKind::Main => MAIN,
        RoadKind::Motorway => MOTORWAY,
    };
    interpolate(stops, zoom, 2.0)
}

/// How far a road's casing reaches beyond its edge, or `None` where it is not drawn
/// (below zoom 11).
#[must_use]
pub fn casing_width(zoom: f32) -> Option<f32> {
    (zoom >= 11.0).then(|| {
        interpolate(
            &[(11.0, 0.8), (14.0, 1.2), (16.0, 1.6), (18.0, 2.0)],
            zoom,
            1.0,
        )
    })
}

#[must_use]
pub fn coast_width(zoom: f32) -> f32 {
    interpolate(&[(6.0, 0.8), (10.0, 1.2), (14.0, 1.8)], zoom, 1.0)
}

#[must_use]
pub fn route_width(zoom: f32) -> f32 {
    interpolate(&[(6.0, 0.8), (12.0, 1.6), (16.0, 3.0)], zoom, 1.0)
}

/// Logical pixels per pixel of a stored picture, for each unit of the style's
/// icon size. A little more than a tablet of density 2 gives, since a monitor is
/// looked at from farther away.
const ICON_PIXEL: f32 = 0.6;

/// How large a picture is drawn: logical pixels for each of its own. The same for every
/// kind, since the builder stores them all in one standard size.
#[must_use]
pub fn icon_scale(zoom: f32) -> f32 {
    interpolate(&[(11.0, 0.4), (15.0, 0.58), (18.0, 0.78)], zoom, 1.0) * ICON_PIXEL
}

/// The room a picture keeps clear round itself, in logical pixels.
#[must_use]
pub fn icon_padding(kind: IconKind) -> f32 {
    match kind {
        IconKind::Facility => 2.0,
        IconKind::Logo | IconKind::TrafficLight => 3.0,
    }
}

/// The text size of a facility's name, and the zoom it appears at.
pub const FACILITY_NAME: (f32, f32) = (12.0, 12.0);

/// The text size of a ferry or train line's name, which is not shown from afar.
#[must_use]
pub fn route_text_size(zoom: f32) -> Option<f32> {
    (zoom >= 8.0).then(|| interpolate(&[(8.0, 10.0), (14.0, 13.0)], zoom, 1.0))
}

/// The text size of a city of `rank` (1 largest).
#[must_use]
pub fn place_text_size(rank: u8, zoom: f32) -> f32 {
    let (far, near) = match rank {
        1 => (12.0, 20.0),
        2 => (11.0, 18.0),
        3 => (10.0, 16.0),
        _ => (9.0, 14.0),
    };
    interpolate(&[(6.0, far), (14.0, near)], zoom, 1.0)
}

/// The text size of a country name, which is only shown from afar.
#[must_use]
pub fn country_text_size(zoom: f32) -> Option<f32> {
    (zoom < 9.0).then(|| interpolate(&[(6.0, 12.0), (9.0, 16.0)], zoom, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_between_stops_is_in_between_and_held_beyond_them() {
        let stops = [(6.0, 1.0), (10.0, 5.0)];
        assert_eq!(interpolate(&stops, 0.0, 1.0), 1.0);
        assert_eq!(interpolate(&stops, 8.0, 1.0), 3.0);
        assert_eq!(interpolate(&stops, 20.0, 1.0), 5.0);
        // Exponential: slower at first, so the midpoint is below the straight line's.
        let mid = interpolate(&stops, 8.0, 2.0);
        assert!(mid > 1.0 && mid < 3.0, "{mid}");
        assert_eq!(interpolate(&stops, 10.0, 2.0), 5.0);
    }

    #[test]
    fn road_widths_match_the_tablets_style_at_its_stops() {
        assert!((road_width(RoadKind::Motorway, 12.0) - 2.8).abs() < 1e-4);
        assert!((road_width(RoadKind::Local, 16.0) - 5.024).abs() < 1e-4);
        assert!(road_width(RoadKind::Main, 15.0) > road_width(RoadKind::Main, 14.0));
        assert!(road_width(RoadKind::Motorway, 13.0) > road_width(RoadKind::Local, 13.0));
    }

    #[test]
    fn a_road_near_a_crossing_goes_from_its_own_color_to_that_of_the_crossing() {
        for style in [&LIGHT, &DARK] {
            assert_eq!(style.road_shade(0), style.road);
            assert_eq!(style.road_shade(-MAX_ROAD_RISE), style.sunk);
            assert_eq!(style.road_shade(MAX_ROAD_RISE), style.raised);
            assert_eq!(style.road_shade(i8::MIN), style.sunk);
        }
        assert_eq!(LIGHT.road_shade(-MAX_ROAD_RISE / 2), 0xe4eaed);
    }

    #[test]
    fn casings_appear_at_their_zoom() {
        assert_eq!(casing_width(10.9), None);
        assert!(casing_width(11.0).is_some());
    }

    #[test]
    fn the_bands_stay_at_every_zoom_and_the_ground_changes_color_with_height() {
        assert!((LIGHT.contour_opacity(6.0) - 0.85).abs() < 1e-6);
        assert!((DARK.contour_opacity(6.0) - 0.8).abs() < 1e-6);
        assert!((LIGHT.contour_opacity(9.0) - 0.75).abs() < 1e-6);
        assert!((LIGHT.contour_opacity(16.0) - 0.55).abs() < 1e-6);
        assert!((DARK.contour_opacity(14.0) - 0.5).abs() < 1e-6);
        let style = &LIGHT;
        assert_eq!(style.contour_color(-500), 0xb0d9c6);
        assert_eq!(style.contour_color(0), 0xc4e3c5);
        assert_eq!(style.contour_color(190), 0xc9ab8c);
        assert_eq!(style.contour_color(900), 0xc9bab0);
        let between = style.contour_color(10);
        assert_ne!(between, 0xc4e3c5);
        assert_ne!(between, 0xd3e8c1);
    }

    #[test]
    fn the_flat_land_fades_in_as_the_bands_fade_out_and_differs_from_the_sea() {
        assert_eq!(MapStyle::land_opacity(9.0), 0.0);
        assert_eq!(MapStyle::land_opacity(10.0), 0.0);
        assert!((MapStyle::land_opacity(10.5) - 0.5).abs() < 1e-6);
        assert_eq!(MapStyle::land_opacity(12.0), 1.0);
        for style in [&LIGHT, &DARK] {
            assert_ne!(style.land, style.background);
        }
    }

    #[test]
    fn countries_are_named_only_from_afar() {
        assert!(country_text_size(8.0).is_some());
        assert!(country_text_size(9.0).is_none());
        assert!(place_text_size(1, 14.0) > place_text_size(4, 14.0));
    }

    #[test]
    fn light_and_dark_are_different_maps() {
        assert_ne!(
            MapStyle::for_mode(true).background,
            MapStyle::for_mode(false).background
        );
        assert_ne!(
            LIGHT.prefab_color(AreaKind::Green),
            LIGHT.prefab_color(AreaKind::Light)
        );
    }
}
