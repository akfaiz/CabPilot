//! Where the map is looking: the arithmetic of panning and zooming, apart from
//! any window.
//!
//! The map plane is a square of side 1 ("world units"): `(0, 0)` is its north
//! west corner. The tile at zoom `z` is the cell `(x, y)` of a `2^z` grid over it
//! (the Web Mercator scheme the package is written in). A zoom here is the one
//! the tablet's style is written for: at zoom `z` a tile of zoom `z` is
//! [`TILE_PX`] logical pixels wide.

use map_tiles::{PackageView, TileId, WORLD_SPAN_M};

/// How wide a tile is on screen at its own zoom, in logical pixels. 512 is the
/// size MapLibre draws vector tiles at, so zoom levels agree with the tablet's.
pub const TILE_PX: f64 = 512.0;
/// How far past the game's square the view may be moved, as a share of its side.
const OVERSCROLL: f64 = 0.25;
/// How much of the window the game's part of the map fills when it is fitted.
const FIT_SHARE: f64 = 0.9;
/// How far beyond the deepest tiles the view may zoom: they are drawn larger.
const OVERZOOM: f64 = 2.0;
/// How far out past the shallowest tiles the view may zoom.
const UNDERZOOM: f64 = 1.0;

/// The part of the map plane on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// The world point at the middle of the view.
    center: [f64; 2],
    zoom: f64,
    /// The view's size in logical pixels.
    size: [f64; 2],
    /// The package's square on the plane: west, north, east, south.
    extent: [f64; 4],
    /// The game's own part of it, the same way; the square itself when the package
    /// is no more than that.
    home: [f64; 4],
    /// Whether the package goes on past the game's part.
    beyond: bool,
    min_tile_zoom: u8,
    max_tile_zoom: u8,
}

impl Viewport {
    /// A view of `size` logical pixels over the package, showing the game's part of it.
    #[must_use]
    pub fn new(size: [f64; 2], package: &PackageView) -> Self {
        // The square is centered on the plane's middle (longitude 0, latitude 0).
        let square = package.projection;
        let half = square.span / WORLD_SPAN_M / 2.0;
        let extent = [0.5 - half, 0.5 - half, 0.5 + half, 0.5 + half];
        let home = package.home.map_or(extent, |home| {
            let x = |x: f64| extent[0] + (x - square.origin_x) / WORLD_SPAN_M;
            let z = |z: f64| extent[1] + (z - square.origin_z) / WORLD_SPAN_M;
            [x(home.min_x), z(home.min_z), x(home.max_x), z(home.max_z)]
        });
        let mut viewport = Self {
            center: [0.5, 0.5],
            zoom: 0.0,
            size: [size[0].max(1.0), size[1].max(1.0)],
            extent,
            home,
            beyond: package.home.is_some(),
            min_tile_zoom: package.min_zoom,
            max_tile_zoom: package.max_zoom,
        };
        viewport.fit();
        viewport
    }

    #[must_use]
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        self.size
    }

    /// Pixels per world unit.
    #[must_use]
    pub fn scale(&self) -> f64 {
        TILE_PX * self.zoom.exp2()
    }

    /// The zoom at which a box on the plane fills most of the view.
    fn fit_zoom(&self, part: [f64; 4]) -> f64 {
        let zoom = |axis: usize| {
            let side = (part[axis + 2] - part[axis]).max(f64::MIN_POSITIVE);
            (self.size[axis] * FIT_SHARE / (TILE_PX * side)).log2()
        };
        zoom(0).min(zoom(1))
    }

    /// The lowest and highest zoom: a little beyond what the package has, and
    /// never so close that the whole map cannot be seen. A map of the whole world has
    /// nothing round it to see, so it goes no farther out than to fill the view.
    fn zoom_range(&self) -> (f64, f64) {
        let whole = self.fit_zoom(self.extent);
        let low = f64::from(self.min_tile_zoom) - UNDERZOOM;
        (
            if self.beyond { whole } else { low.min(whole) },
            f64::from(self.max_tile_zoom) + OVERZOOM,
        )
    }

    /// True when the view can be brought closer.
    #[must_use]
    pub fn can_zoom_in(&self) -> bool {
        self.zoom < self.zoom_range().1 - 1e-9
    }

    /// True when the view can be taken farther out.
    #[must_use]
    pub fn can_zoom_out(&self) -> bool {
        self.zoom > self.zoom_range().0 + 1e-9
    }

    /// Show the whole of the game's part, centered.
    pub fn fit(&mut self) {
        self.center = [
            f64::midpoint(self.home[0], self.home[2]),
            f64::midpoint(self.home[1], self.home[3]),
        ];
        self.zoom = self.fit_zoom(self.home);
        self.clamp();
    }

    /// The view changed size (the window was resized); the middle stays put.
    pub fn set_size(&mut self, size: [f64; 2]) {
        self.size = [size[0].max(1.0), size[1].max(1.0)];
    }

    /// Move the map under the pointer by `delta` logical pixels.
    pub fn pan_by(&mut self, delta: [f64; 2]) {
        let scale = self.scale();
        self.center[0] -= delta[0] / scale;
        self.center[1] -= delta[1] / scale;
        self.clamp();
    }

    /// Change the zoom by `steps` levels, keeping the world point under the
    /// screen point `anchor` where it is.
    pub fn zoom_by(&mut self, steps: f64, anchor: [f64; 2]) {
        let before = self.to_world(anchor);
        let (low, high) = self.zoom_range();
        self.zoom = (self.zoom + steps).clamp(low, high);
        let scale = self.scale();
        self.center = [
            before[0] - (anchor[0] - self.size[0] / 2.0) / scale,
            before[1] - (anchor[1] - self.size[1] / 2.0) / scale,
        ];
        self.clamp();
    }

    /// Change the zoom around the middle of the view.
    pub fn zoom_by_around_center(&mut self, steps: f64) {
        self.zoom_by(steps, [self.size[0] / 2.0, self.size[1] / 2.0]);
    }

    fn clamp(&mut self) {
        let (low, high) = self.zoom_range();
        self.zoom = self.zoom.clamp(low, high);
        let margin = (self.extent[2] - self.extent[0]) * OVERSCROLL;
        self.center[0] = self.center[0].clamp(self.extent[0] - margin, self.extent[2] + margin);
        self.center[1] = self.center[1].clamp(self.extent[1] - margin, self.extent[3] + margin);
    }

    /// Where a world point is on screen, in logical pixels from the view's top left.
    #[must_use]
    pub fn to_screen(self, world: [f64; 2]) -> [f64; 2] {
        let scale = self.scale();
        [
            self.size[0] / 2.0 + (world[0] - self.center[0]) * scale,
            self.size[1] / 2.0 + (world[1] - self.center[1]) * scale,
        ]
    }

    /// The world point at a screen point.
    #[must_use]
    pub fn to_world(self, screen: [f64; 2]) -> [f64; 2] {
        let scale = self.scale();
        [
            self.center[0] + (screen[0] - self.size[0] / 2.0) / scale,
            self.center[1] + (screen[1] - self.size[1] / 2.0) / scale,
        ]
    }

    /// The zoom of the tiles to draw: the whole zoom nearest the view's, kept
    /// within what the package has.
    #[must_use]
    pub fn tile_zoom(&self) -> u8 {
        let nearest = self.zoom.round().clamp(0.0, 24.0) as u8;
        nearest.clamp(self.min_tile_zoom, self.max_tile_zoom)
    }

    /// The tile's top left on screen and its side, in logical pixels.
    #[must_use]
    pub fn tile_rect(&self, id: TileId) -> ([f64; 2], f64) {
        let tiles = f64::from(id.zoom).exp2();
        let origin = self.to_screen([f64::from(id.x) / tiles, f64::from(id.y) / tiles]);
        (origin, self.scale() / tiles)
    }

    /// The tiles of [`Viewport::tile_zoom`] that touch the view and the game's
    /// square, north to south, west to east.
    #[must_use]
    pub fn visible_tiles(&self) -> Vec<TileId> {
        let zoom = self.tile_zoom();
        let tiles = f64::from(zoom).exp2();
        let top_left = self.to_world([0.0, 0.0]);
        let bottom_right = self.to_world(self.size);
        let range = |low: f64, high: f64, extent_low: f64, extent_high: f64| {
            let low = low.max(extent_low) * tiles;
            let high = high.min(extent_high) * tiles;
            if high < low {
                return None;
            }
            let last = tiles - 1.0;
            Some((
                low.floor().clamp(0.0, last) as u32,
                high.floor().clamp(0.0, last) as u32,
            ))
        };
        let (Some((x0, x1)), Some((y0, y1))) = (
            range(top_left[0], bottom_right[0], self.extent[0], self.extent[2]),
            range(top_left[1], bottom_right[1], self.extent[1], self.extent[3]),
        ) else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                ids.push(TileId { zoom, x, y });
            }
        }
        ids
    }
}

#[cfg(test)]
mod tests {
    use map_tiles::{HomeBox, MercatorProjection};

    use super::*;

    fn package() -> PackageView {
        PackageView {
            min_zoom: 6,
            max_zoom: 14,
            projection: MercatorProjection::new(-1_000_000.0, -1_000_000.0, 2_000_000.0).unwrap(),
            home: None,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_game_square_is_where_the_projection_puts_it() {
        let package = package();
        let viewport = Viewport::new([800.0, 600.0], &package);
        // The corner of the game's square, by the projection itself, at zoom 0.
        let (x, y) = package
            .projection
            .tile_position(-1_000_000.0, -1_000_000.0, 0)
            .unwrap();
        assert!(close(viewport.extent[0], x));
        assert!(close(viewport.extent[1], y));
    }

    #[test]
    fn a_new_view_shows_all_of_the_map_centered() {
        let viewport = Viewport::new([800.0, 600.0], &package());
        let corner = viewport.to_screen([viewport.extent[0], viewport.extent[1]]);
        let far = viewport.to_screen([viewport.extent[2], viewport.extent[3]]);
        assert!(corner[0] >= 0.0 && corner[1] >= 0.0, "{corner:?}");
        assert!(far[0] <= 800.0 && far[1] <= 600.0, "{far:?}");
        // Square, centered, and filling most of the short side.
        assert!(close(far[1] - corner[1], far[0] - corner[0]));
        assert!(close(corner[0] + far[0], 800.0));
        assert!(close(corner[1] + far[1], 600.0));
        assert!((far[1] - corner[1]) > 600.0 * 0.85);
    }

    #[test]
    fn a_map_that_goes_on_past_the_game_opens_on_the_game_and_can_be_seen_whole() {
        let package = PackageView {
            home: Some(HomeBox {
                min_x: 200_000.0,
                min_z: -600_000.0,
                max_x: 600_000.0,
                max_z: -400_000.0,
            }),
            ..package()
        };
        let mut viewport = Viewport::new([800.0, 600.0], &package);
        let middle = package
            .projection
            .tile_position(400_000.0, -500_000.0, 0)
            .unwrap();
        assert!(close(viewport.center[0], middle.0) && close(viewport.center[1], middle.1));
        let west = viewport.to_screen([viewport.home[0], viewport.home[1]]);
        let east = viewport.to_screen([viewport.home[2], viewport.home[3]]);
        // Twice as wide as high: the width decides.
        assert!((east[0] - west[0] - 800.0 * FIT_SHARE).abs() < 1e-6);
        assert!((east[1] - west[1] - 400.0 * FIT_SHARE).abs() < 1e-6);

        let first = viewport;
        viewport.zoom_by_around_center(-100.0);
        assert!(close(viewport.zoom(), viewport.fit_zoom(viewport.extent)));
        viewport.fit();
        assert_eq!(viewport, first);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        let anchor = [650.0, 120.0];
        let before = viewport.to_world(anchor);
        viewport.zoom_by(1.5, anchor);
        let after = viewport.to_world(anchor);
        assert!(close(before[0], after[0]) && close(before[1], after[1]));
        viewport.zoom_by(-0.7, anchor);
        let again = viewport.to_world(anchor);
        assert!(close(before[0], again[0]) && close(before[1], again[1]));
    }

    #[test]
    fn dragging_moves_the_map_with_the_pointer() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        viewport.zoom_by_around_center(2.0);
        let point = viewport.to_world([400.0, 300.0]);
        let before = viewport.to_screen(point);
        viewport.pan_by([30.0, -12.0]);
        let after = viewport.to_screen(point);
        assert!(close(after[0] - before[0], 30.0));
        assert!(close(after[1] - before[1], -12.0));
    }

    #[test]
    fn the_view_cannot_leave_the_map_or_zoom_past_its_limits() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        viewport.pan_by([1.0e9, 1.0e9]);
        assert!(viewport.center[0] >= viewport.extent[0] - 1.0);
        assert!(viewport.center[0] <= viewport.extent[2] + 1.0);
        viewport.zoom_by_around_center(100.0);
        assert!(close(viewport.zoom(), 16.0));
        viewport.zoom_by_around_center(-100.0);
        // Out as far as the whole map fits the view, which is farther than the package's own range.
        assert!(close(viewport.zoom(), viewport.fit_zoom(viewport.extent)));
        assert!(viewport.zoom() < 5.0);
    }

    #[test]
    fn the_tile_zoom_stays_within_the_package() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        assert_eq!(viewport.tile_zoom(), 6);
        viewport.zoom_by_around_center(100.0);
        assert_eq!(viewport.tile_zoom(), 14);
        viewport.zoom_by_around_center(-3.2);
        assert_eq!(viewport.tile_zoom(), 13);
    }

    #[test]
    fn the_tiles_to_draw_are_those_that_touch_the_view_and_the_game() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        let all = viewport.visible_tiles();
        assert!(!all.is_empty());
        assert!(all.iter().all(|id| id.zoom == 6));
        // The game's square is a small part of the plane: a few tiles hold it.
        assert!(all.len() <= 16, "{all:?}");

        viewport.zoom_by_around_center(100.0);
        let near = viewport.visible_tiles();
        assert!(!near.is_empty() && near.len() <= 12, "{}", near.len());
        // Each tile drawn is on screen at least in part.
        for id in near {
            let (origin, side) = viewport.tile_rect(id);
            assert!(origin[0] < 800.0 && origin[0] + side > 0.0);
            assert!(origin[1] < 600.0 && origin[1] + side > 0.0);
        }
    }

    #[test]
    fn a_tile_is_512_pixels_at_its_own_whole_zoom() {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        viewport.zoom_by_around_center(10.0 - viewport.zoom());
        assert!(close(viewport.zoom(), 10.0));
        let (_, side) = viewport.tile_rect(TileId {
            zoom: 10,
            x: 512,
            y: 512,
        });
        assert!(close(side, TILE_PX));
    }
}
