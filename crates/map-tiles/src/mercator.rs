//! The synthetic Mercator projection (`cabpilot-mercator-v1`,
//! `docs/protocol/map-package.md`).
//!
//! MapLibre is Web Mercator and the game is a flat plane in meters, so the map
//! is drawn through a made-up placement: a square game extent
//! `[origin_x, origin_x + span) x [origin_z, origin_z + span)` sits on the
//! Mercator plane with its center at longitude 0, latitude 0, one game meter
//! per Mercator meter, north up (game z grows south). The numbers are for
//! drawing only and mean no real place. Distances, routing, telemetry and
//! heading stay in game units.
//!
//! Because Web Mercator tiles are a plain grid in Mercator meters, the tile
//! math needs no latitude at all: `u = x - cx + W/2`, `v = z - cz + W/2` with
//! `W = 2 * pi * R` the width of the world, and the tile coordinate at zoom
//! `z` is `(u, v) * 2^z / W`. Longitude and latitude are only needed for the
//! package bounds and for placing the truck marker on the client.
//!
//! Checked against `docs/protocol/fixtures/mercator.json`.

use serde::{Deserialize, Serialize};

use crate::tile::{MAX_ZOOM, ProjectionError, TileId};

/// Sphere radius of Web Mercator (EPSG:3857), meters.
pub const EARTH_RADIUS_M: f64 = 6_378_137.0;

/// Width of the Web Mercator world, meters.
pub const WORLD_SPAN_M: f64 = 2.0 * std::f64::consts::PI * EARTH_RADIUS_M;

/// The projection parameters, as stored in a package's manifest.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MercatorProjection {
    pub origin_x: f64,
    pub origin_z: f64,
    pub span: f64,
}

/// The projection block of a v2 manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MercatorInfo {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub projection: MercatorProjection,
    /// Which way z grows on the map: always `south`.
    pub z_positive: String,
    pub earth_radius_m: f64,
}

impl MercatorProjection {
    /// The name this projection goes by in a manifest.
    pub const TYPE: &'static str = "cabpilot-mercator-v1";

    pub fn new(origin_x: f64, origin_z: f64, span: f64) -> Result<Self, ProjectionError> {
        if ![origin_x, origin_z, span].iter().all(|v| v.is_finite()) || span <= 0.0 {
            return Err(ProjectionError::NotFinite);
        }
        Ok(Self {
            origin_x,
            origin_z,
            span,
        })
    }

    /// The manifest block for this projection.
    #[must_use]
    pub fn info(&self) -> MercatorInfo {
        MercatorInfo {
            kind: Self::TYPE.to_owned(),
            projection: *self,
            z_positive: "south".to_owned(),
            earth_radius_m: EARTH_RADIUS_M,
        }
    }

    /// Center of the extent in game meters.
    #[must_use]
    pub fn center(&self) -> (f64, f64) {
        (
            self.origin_x + self.span / 2.0,
            self.origin_z + self.span / 2.0,
        )
    }

    /// True if the point is finite and inside the extent (half-open).
    #[must_use]
    pub fn contains(&self, x: f64, z: f64) -> bool {
        let inside = |c: f64| c.is_finite() && (0.0..self.span).contains(&c);
        inside(x - self.origin_x) && inside(z - self.origin_z)
    }

    /// Mercator meters `(mx, my)` from the center, north up. No bounds check.
    #[must_use]
    pub fn mercator(&self, x: f64, z: f64) -> (f64, f64) {
        let (cx, cz) = self.center();
        (x - cx, -(z - cz))
    }

    /// Synthetic `(longitude, latitude)` in degrees, if the point is inside the extent.
    #[must_use]
    pub fn to_lon_lat(&self, x: f64, z: f64) -> Option<(f64, f64)> {
        self.contains(x, z).then(|| {
            let (mx, my) = self.mercator(x, z);
            (
                (mx / EARTH_RADIUS_M).to_degrees(),
                (2.0 * (my / EARTH_RADIUS_M).exp().atan() - std::f64::consts::FRAC_PI_2)
                    .to_degrees(),
            )
        })
    }

    /// Inverse of [`to_lon_lat`](Self::to_lon_lat): game `(x, z)` for a synthetic
    /// longitude and latitude, if it lands inside the extent.
    #[must_use]
    pub fn from_lon_lat(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        if !(lon.is_finite() && lat.is_finite() && lat.abs() < 90.0) {
            return None;
        }
        let mx = lon.to_radians() * EARTH_RADIUS_M;
        let my = EARTH_RADIUS_M
            * (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0)
                .tan()
                .ln();
        let (cx, cz) = self.center();
        let (x, z) = (mx + cx, cz - my);
        self.contains(x, z).then_some((x, z))
    }

    /// Fractional tile coordinates at `zoom` (whole part: the tile; the tile
    /// grid is `2^zoom` wide, row 0 is the northern edge of the world).
    /// No bounds check against the extent.
    pub fn tile_position(&self, x: f64, z: f64, zoom: u8) -> Result<(f64, f64), ProjectionError> {
        let n = tiles_per_side(zoom)?;
        let (mx, my) = self.mercator(x, z);
        Ok((
            (mx + WORLD_SPAN_M / 2.0) / WORLD_SPAN_M * n,
            (WORLD_SPAN_M / 2.0 - my) / WORLD_SPAN_M * n,
        ))
    }

    /// The tile that holds the point at `zoom`, or `None` outside the extent.
    pub fn tile_of(&self, x: f64, z: f64, zoom: u8) -> Result<Option<TileId>, ProjectionError> {
        let (fx, fy) = self.tile_position(x, z, zoom)?;
        Ok(self.contains(x, z).then(|| TileId {
            zoom,
            x: fx.floor() as u32,
            y: fy.floor() as u32,
        }))
    }

    /// Inclusive range `(x0, y0, x1, y1)` of the tiles at `zoom` that touch the extent.
    pub fn tile_range(&self, zoom: u8) -> Result<(u32, u32, u32, u32), ProjectionError> {
        let (x0, y0) = self.tile_position(self.origin_x, self.origin_z, zoom)?;
        let (x1, y1) =
            self.tile_position(self.origin_x + self.span, self.origin_z + self.span, zoom)?;
        // The far edge is outside the extent: a value exactly on a tile edge belongs to the tile before it.
        let last = |v: f64| ((v.ceil() as u32).max(1)) - 1;
        Ok((x0.floor() as u32, y0.floor() as u32, last(x1), last(y1)))
    }

    /// Game meters that one tile unit stands for at `zoom` with `extent` units per tile.
    pub fn meters_per_unit(&self, zoom: u8, extent: u32) -> Result<f64, ProjectionError> {
        Ok(WORLD_SPAN_M / (tiles_per_side(zoom)? * f64::from(extent)))
    }

    /// `(min_lon, min_lat, max_lon, max_lat)` of the extent, degrees.
    #[must_use]
    pub fn lon_lat_bounds(&self) -> (f64, f64, f64, f64) {
        let half = self.span / 2.0;
        // The corners of the extent; the far edge is excluded from the extent
        // itself, so evaluate the corners directly rather than through `contains`.
        let lon = |mx: f64| (mx / EARTH_RADIUS_M).to_degrees();
        let lat = |my: f64| {
            (2.0 * (my / EARTH_RADIUS_M).exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees()
        };
        (lon(-half), lat(-half), lon(half), lat(half))
    }
}

fn tiles_per_side(zoom: u8) -> Result<f64, ProjectionError> {
    if zoom > MAX_ZOOM {
        return Err(ProjectionError::ZoomTooHigh(zoom));
    }
    Ok(f64::from(1_u32 << zoom))
}
