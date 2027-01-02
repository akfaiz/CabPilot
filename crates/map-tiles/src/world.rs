//! The rest of the world: real land and lakes, put on the plane of a game that
//! draws the real world. And the borders of the real countries, which no game has.
//!
//! The picture the game draws under its map ends where its painter stopped
//! (Africa, Russia). Past it the land comes from Natural Earth, a public domain
//! map, kept in `data/world.bin` (made by `tools/world-data`).
//!
//! The games place the real world with a Lambert conformal conic projection,
//! given in their `climate.sii`. It fits the land the game has, but not the
//! world: the southern half grows without limit, and the world is cut open
//! opposite its center. So [`WorldProjection`] is the game's own projection near the
//! center and passes smoothly into an equal-area azimuthal one, which holds the
//! whole world in one disc with no cut.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

/// Radius of the sphere the games use, meters.
const EARTH_M: f64 = 6_370_997.0;
/// How far from the center (degrees of arc) the game's own projection starts to
/// give way, and where it is gone.
const LEAVE_ARC: [f64; 2] = [40.0, 60.0];
/// The same for the difference in longitude: the conic projection is cut open
/// at 180 degrees.
const LEAVE_LONGITUDE: [f64; 2] = [75.0, 140.0];
/// The same for the latitude, the first in degrees north of the center: at the
/// pole all longitudes have to meet in one point.
const LEAVE_LATITUDE: [f64; 2] = [31.0, 88.0];
/// The longest piece of an outline, in degrees, that is drawn as a straight line.
const STEP_DEGREES: f64 = 0.5;
/// Units of a degree in the stored data.
const UNITS: f64 = 100.0;
const MAGIC: &[u8; 8] = b"CPWORLD2";
/// The most the data may be when unpacked.
const MAX_BYTES: u64 = 16 << 20;

/// The version of the data, of how it is projected and of how the borders are moved to
/// the roads, in the identity of a package that uses it.
pub const WORLD_VERSION: u32 = 2;

/// How a game places the real world on its plane, from its `climate.sii`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldPlacement {
    /// `standard_paralel_1` and `standard_paralel_2`, degrees north.
    pub parallels: [f64; 2],
    /// `map_origin`: latitude and longitude of the center, degrees.
    pub origin: [f64; 2],
    /// `map_offset`: the game position (x, z) of the center, meters.
    pub offset: [f64; 2],
    /// `map_factor`: degrees to a game meter, south (negative) and east.
    pub factor: [f64; 2],
}

/// From longitude and latitude to the plane of a game.
#[derive(Clone, Copy, Debug)]
pub struct WorldProjection {
    placement: WorldPlacement,
    /// The cone constant, its scale, and the distance of the center from the cone's tip.
    n: f64,
    f: f64,
    rho0: f64,
}

fn smooth(v: f64, [from, to]: [f64; 2]) -> f64 {
    let x = ((v - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl WorldProjection {
    /// The projection of a placement, or `None` if its numbers make no northern cone.
    #[must_use]
    pub fn new(placement: WorldPlacement) -> Option<Self> {
        let WorldPlacement {
            parallels: [low, high],
            origin: [latitude, longitude],
            offset,
            factor,
        } = placement;
        let usable = low > 0.0
            && high > low
            && high < 90.0
            && (0.0..80.0).contains(&latitude)
            && longitude.abs() <= 180.0
            && offset.iter().all(|v| v.is_finite())
            && factor
                .iter()
                .all(|v| v.is_finite() && (1e-6..1e-2).contains(&v.abs()));
        if !usable {
            return None;
        }
        let (a, b) = (low.to_radians(), high.to_radians());
        let n = (a.cos() / b.cos()).ln() / (cone(b) / cone(a)).ln();
        let f = a.cos() * cone(a).powf(n) / n;
        let rho0 = f / cone(latitude.to_radians()).powf(n);
        (n.is_finite() && f.is_finite() && rho0.is_finite()).then_some(Self {
            placement,
            n,
            f,
            rho0,
        })
    }

    /// The game position `[x, z]` of a longitude and latitude in degrees.
    #[must_use]
    pub fn project(&self, longitude: f64, latitude: f64) -> [f64; 2] {
        let [center_latitude, center_longitude] = self.placement.origin;
        let turned = (longitude - center_longitude + 180.0).rem_euclid(360.0) - 180.0;
        let (phi, lambda) = (latitude.to_radians(), turned.to_radians());
        let phi0 = center_latitude.to_radians();
        let cos_arc = phi0.sin() * phi.sin() + phi0.cos() * phi.cos() * lambda.cos();
        let arc = cos_arc.clamp(-1.0, 1.0).acos().to_degrees();
        let kept = (1.0 - smooth(arc, LEAVE_ARC))
            * (1.0 - smooth(turned.abs(), LEAVE_LONGITUDE))
            * (1.0
                - smooth(
                    latitude,
                    [center_latitude + LEAVE_LATITUDE[0], LEAVE_LATITUDE[1]],
                ));
        // East and north of the center, in radii of the Earth.
        let mut at = [0.0; 2];
        if kept > 0.0 {
            let rho = self.f / cone(phi).powf(self.n);
            let theta = self.n * lambda;
            at = [
                kept * rho * theta.sin(),
                kept * (self.rho0 - rho * theta.cos()),
            ];
        }
        if kept < 1.0 {
            let k = (2.0 / (1.0 + cos_arc).max(1e-12)).sqrt() * (1.0 - kept);
            at[0] += k * phi.cos() * lambda.sin();
            at[1] += k * (phi0.cos() * phi.sin() - phi0.sin() * phi.cos() * lambda.cos());
        }
        let [south, east] = self.placement.factor;
        // The game's factors are degrees of its sphere to a meter: the radius cancels out.
        [
            self.placement.offset[0] + at[0].to_degrees() / east,
            self.placement.offset[1] + at[1].to_degrees() / south,
        ]
    }

    /// Whether a place on the plane is so near the center that the projection is the game's own
    /// there. Farther out it gives way to one that shows the whole world.
    #[must_use]
    pub fn is_own_at(&self, [x, z]: [f64; 2]) -> bool {
        let WorldPlacement { offset, factor, .. } = self.placement;
        let (east, north) = ((x - offset[0]) * factor[1], (z - offset[1]) * factor[0]);
        north <= LEAVE_LATITUDE[0] && east.hypot(north) <= LEAVE_ARC[0]
    }

    /// Meters of the real world to a game meter, about.
    #[must_use]
    pub fn scale(&self) -> f64 {
        self.placement.factor[1].abs() * EARTH_M.to_radians()
    }
}

/// `tan(45 degrees + phi / 2)`: how a cone sees a latitude.
fn cone(phi: f64) -> f64 {
    (std::f64::consts::FRAC_PI_4 + phi / 2.0).tan()
}

/// An outline and its holes; every ring closed implicitly.
pub type Outline = Vec<Vec<[f64; 2]>>;

/// A border between two countries, or two states of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    /// What lies left and right of the line as one goes along it, north being up: a
    /// country by its ISO 3166-1 code of three letters (`deu`), a state of the USA or a
    /// province of Canada by that of ISO 3166-2 without the dash (`usnv`). They are the
    /// codes the games give their countries (`iso_country_code`), Kosovo's `xxk` too.
    pub sides: [String; 2],
    pub points: Vec<[f64; 2]>,
}

impl Border {
    /// Which side a country or state lies on: 0 left, 1 right. A state is also on the
    /// side of its country (`usca` at the border of `usa` and `mex`).
    #[must_use]
    pub fn side_of(&self, code: &str) -> Option<usize> {
        let country = match code.as_bytes() {
            [b'u', b's', _, _] => "usa",
            [b'c', b'a', _, _] => "can",
            _ => code,
        };
        self.sides
            .iter()
            .position(|side| side == code || side == country)
    }

    /// Whether it is one between two states of a country.
    #[must_use]
    pub fn is_of_states(&self) -> bool {
        self.sides.iter().all(|side| side.len() == 4)
    }
}

/// The land, the lakes and the borders of the world, in longitude and latitude.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub land: Vec<Outline>,
    pub lakes: Vec<Outline>,
    /// Those nobody disputes.
    pub borders: Vec<Border>,
}

impl World {
    /// The world that comes with the app.
    ///
    /// # Panics
    /// If the data built into the program is damaged, which a test excludes.
    #[must_use]
    pub fn built_in() -> Self {
        Self::from_bytes(include_bytes!("../data/world.bin")).expect("the built-in world map")
    }

    /// The compact form that is kept in the repository: positions in hundredths of a
    /// degree, each as the difference from the one before.
    ///
    /// # Errors
    /// If the compression fails.
    pub fn to_bytes(&self) -> std::io::Result<Vec<u8>> {
        let mut raw = MAGIC.to_vec();
        for outlines in [&self.land, &self.lakes] {
            put(&mut raw, outlines.len() as u64);
            for outline in outlines {
                put(&mut raw, outline.len() as u64);
                for ring in outline {
                    put_points(&mut raw, ring);
                }
            }
        }
        put(&mut raw, self.borders.len() as u64);
        for border in &self.borders {
            for side in &border.sides {
                put(&mut raw, side.len() as u64);
                raw.extend_from_slice(side.as_bytes());
            }
            put_points(&mut raw, &border.points);
        }
        let mut gzip = GzEncoder::new(Vec::new(), Compression::best());
        gzip.write_all(&raw)?;
        gzip.finish()
    }

    /// Reads what [`to_bytes`](Self::to_bytes) wrote.
    ///
    /// # Errors
    /// If the bytes are not such data.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut raw = Vec::new();
        GzDecoder::new(bytes)
            .take(MAX_BYTES)
            .read_to_end(&mut raw)
            .map_err(|e| format!("the world map is not gzip: {e}"))?;
        let mut from = Reader(
            raw.strip_prefix(MAGIC.as_slice())
                .ok_or("not a world map")?,
        );
        let mut world = Self::default();
        for outlines in [&mut world.land, &mut world.lakes] {
            for _ in 0..from.count()? {
                let mut outline = Vec::new();
                for _ in 0..from.count()? {
                    outline.push(from.points()?);
                }
                outlines.push(outline);
            }
        }
        for _ in 0..from.count()? {
            world.borders.push(Border {
                sides: [from.text()?, from.text()?],
                points: from.points()?,
            });
        }
        Ok(world)
    }

    /// The borders on the plane of a game, with points added so that long straight
    /// ones bend as they should.
    #[must_use]
    pub fn borders_on(&self, projection: &WorldProjection) -> Vec<Border> {
        let place = |border: &Border| {
            let mut points = Vec::with_capacity(border.points.len());
            for pair in border.points.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                let step = [b[0] - a[0], b[1] - a[1]];
                let pieces = (step[0].abs().max(step[1].abs()) / STEP_DEGREES).ceil();
                for k in 0..pieces as usize {
                    let t = k as f64 / pieces;
                    points.push(projection.project(a[0] + step[0] * t, a[1] + step[1] * t));
                }
            }
            points.extend(border.points.last().map(|p| projection.project(p[0], p[1])));
            Border {
                sides: border.sides.clone(),
                points,
            }
        };
        self.borders.iter().map(place).collect()
    }

    /// The land and the lakes on the plane of a game.
    #[must_use]
    pub fn on(&self, projection: &WorldProjection) -> WorldLand {
        let place = |outlines: &[Outline]| {
            outlines
                .iter()
                .map(|outline| {
                    outline
                        .iter()
                        .map(|ring| project_ring(ring, projection))
                        .collect()
                })
                .collect()
        };
        WorldLand {
            land: place(&self.land),
            lakes: place(&self.lakes),
        }
    }
}

/// A ring on the game's plane, with points added so that long straight edges
/// (the parallels and meridians that close Antarctica) bend as they should.
fn project_ring(ring: &[[f64; 2]], projection: &WorldProjection) -> Vec<[f64; 2]> {
    // A point on the way along a meridian is left out: the two sides of a cut at
    // longitude 180 do not have the same ones.
    let n = ring.len();
    let ring: Vec<[f64; 2]> = (0..n)
        .filter(|&i| ring[(i + n - 1) % n][0] != ring[i][0] || ring[(i + 1) % n][0] != ring[i][0])
        .map(|i| ring[i])
        .collect();
    let mut out = Vec::with_capacity(ring.len());
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        out.push(projection.project(a[0], a[1]));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        if dx == 0.0 {
            // Along a meridian, at latitudes that do not depend on where the edge
            // starts: land cut at longitude 180 has the same points on both sides
            // and leaves no crack.
            let (first, last) = (
                (a[1].min(b[1]) / STEP_DEGREES).floor() as i64 + 1,
                (a[1].max(b[1]) / STEP_DEGREES).ceil() as i64 - 1,
            );
            let between = (first..=last).map(|k| projection.project(a[0], k as f64 * STEP_DEGREES));
            if dy > 0.0 {
                out.extend(between);
            } else {
                out.extend(between.rev());
            }
            continue;
        }
        let pieces = (dx.abs().max(dy.abs()) / STEP_DEGREES).ceil() as usize;
        for k in 1..pieces {
            let t = k as f64 / pieces as f64;
            out.push(projection.project(a[0] + dx * t, a[1] + dy * t));
        }
    }
    out
}

/// The land of the world in game meters.
#[derive(Clone, Debug)]
pub struct WorldLand {
    land: Vec<Outline>,
    lakes: Vec<Outline>,
}

impl WorldLand {
    /// The box round the land, `(low, high)`, or `None` with no land.
    #[must_use]
    pub fn bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in self.land.iter().flatten().flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    }

    /// Which cells of a grid have their middle on land. `[j * nx + i]` is the cell
    /// whose corner is at `origin + (i, j) * cell`.
    #[must_use]
    pub fn cells(&self, origin: [f64; 2], cell: f64, nx: usize, nz: usize) -> Vec<bool> {
        let mut mask = vec![false; nx * nz];
        for (outlines, value) in [(&self.land, true), (&self.lakes, false)] {
            for outline in outlines {
                fill(&mut mask, origin, cell, (nx, nz), outline, value);
            }
        }
        mask
    }
}

/// Sets the cells whose middle is inside the outline (its rings by the even-odd rule).
fn fill(
    mask: &mut [bool],
    origin: [f64; 2],
    cell: f64,
    (nx, nz): (usize, usize),
    outline: &Outline,
    value: bool,
) {
    // Where the outline crosses the middle line of each row, in cells.
    let mut crossings: Vec<(usize, f64)> = Vec::new();
    for ring in outline {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            // The same order for an edge walked either way, so two shapes that
            // share an edge meet in it exactly.
            let (top, bottom) = if (a[1], a[0]) <= (b[1], b[0]) {
                (*a, b)
            } else {
                (b, *a)
            };
            let row = |z: f64| (z - origin[1]) / cell - 0.5;
            let first = row(top[1]).ceil().max(0.0);
            let last = row(bottom[1]).ceil().min(nz as f64);
            if first >= last || first.is_nan() || last.is_nan() {
                continue;
            }
            for j in first as usize..last as usize {
                let z = origin[1] + (j as f64 + 0.5) * cell;
                let t = (z - top[1]) / (bottom[1] - top[1]);
                let x = top[0] + (bottom[0] - top[0]) * t;
                crossings.push((j, (x - origin[0]) / cell - 0.5));
            }
        }
    }
    crossings.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for pair in crossings.as_chunks::<2>().0 {
        let [(j, from), (_, to)] = *pair;
        let from = from.ceil().clamp(0.0, nx as f64) as usize;
        let to = to.ceil().clamp(0.0, nx as f64) as usize;
        if from < to {
            mask[j * nx + from..j * nx + to].fill(value);
        }
    }
}

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_signed(out: &mut Vec<u8>, v: i64) {
    put(out, ((v << 1) ^ (v >> 63)) as u64);
}

/// A line or a ring: how many points, and each as the difference from the one before.
fn put_points(out: &mut Vec<u8>, points: &[[f64; 2]]) {
    put(out, points.len() as u64);
    let mut last = [0_i64; 2];
    for point in points {
        for k in 0..2 {
            let v = (point[k] * UNITS).round() as i64;
            put_signed(out, v - last[k]);
            last[k] = v;
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn number(&mut self) -> Result<u64, String> {
        let mut v = 0_u64;
        for shift in (0..63).step_by(7) {
            let (byte, rest) = self.0.split_first().ok_or("the world map is cut short")?;
            self.0 = rest;
            v |= u64::from(byte & 0x7f) << shift;
            if *byte < 0x80 {
                return Ok(v);
            }
        }
        Err("a number too long".to_owned())
    }

    fn signed(&mut self) -> Result<i64, String> {
        let v = self.number()?;
        Ok((v >> 1) as i64 ^ -((v & 1) as i64))
    }

    /// What [`put_points`] wrote.
    fn points(&mut self) -> Result<Vec<[f64; 2]>, String> {
        let mut points = Vec::new();
        let mut last = [0_i64; 2];
        for _ in 0..self.count()? {
            for v in &mut last {
                *v = v.checked_add(self.signed()?).ok_or("a number too big")?;
            }
            points.push(last.map(|v| v as f64 / UNITS));
        }
        Ok(points)
    }

    fn text(&mut self) -> Result<String, String> {
        let len = self.count()?;
        let (text, rest) = self.0.split_at(len);
        self.0 = rest;
        String::from_utf8(text.to_vec()).map_err(|_| "a name that is not text".to_owned())
    }

    /// A number of things that follow, each at least a byte long.
    fn count(&mut self) -> Result<usize, String> {
        let n = self.number()?;
        usize::try_from(n)
            .ok()
            .filter(|n| *n <= self.0.len())
            .ok_or_else(|| "more things than there are bytes".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ETS2: WorldPlacement = WorldPlacement {
        parallels: [37.0, 65.0],
        origin: [50.0, 15.0],
        offset: [16_660.0, 4150.0],
        factor: [-1.715_708_75e-4, 1.729_241_463e-4],
    };
    const ATS: WorldPlacement = WorldPlacement {
        parallels: [33.0, 45.0],
        origin: [39.0, -96.0],
        offset: [0.0, 0.0],
        factor: [-1.770_623_4e-4, 1.766_899_48e-4],
    };

    fn near(at: [f64; 2], want: [f64; 2], within: f64) -> bool {
        (at[0] - want[0]).hypot(at[1] - want[1]) <= within
    }

    #[test]
    fn real_cities_are_where_the_projection_of_the_game_has_them() {
        // Computed with a separate implementation of the conic formulas in Python.
        let ets = WorldProjection::new(ETS2).unwrap();
        for (lon, lat, want) in [
            (13.4, 52.52, [11_199.0, -10_159.0]),
            (-0.12, 51.5, [-35_760.0, -9826.0]),
            (-3.7, 40.42, [-63_780.0, 48_260.0]),
            (28.98, 41.0, [76_458.0, 49_578.0]),
        ] {
            let at = ets.project(lon, lat);
            assert!(near(at, want, 2.0), "{lon} {lat}: {at:?}");
        }
        let ats = WorldProjection::new(ATS).unwrap();
        assert!(near(ats.project(-104.99, 39.74), [-38_849.0, -6076.0], 2.0));
        assert!(near(ats.project(-96.0, 39.0), [0.0, 0.0], 1e-6));
        assert!((19.0..20.0).contains(&ets.scale()));
    }

    #[test]
    fn the_whole_world_is_on_the_plane_once_with_no_fold_and_no_cut() {
        for placement in [ETS2, ATS] {
            let p = WorldProjection::new(placement).unwrap();
            let [lat0, lon0] = placement.origin;
            for i in 0..360 {
                for j in 0..179 {
                    let (lon, lat) = (f64::from(i) - 180.0, f64::from(j) - 89.0);
                    let arc = (lat0.to_radians().sin() * lat.to_radians().sin()
                        + lat0.to_radians().cos()
                            * lat.to_radians().cos()
                            * (lon - lon0).to_radians().cos())
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees();
                    if arc > 165.0 {
                        continue;
                    }
                    let h = 1e-3;
                    let (a, b, c) = (
                        p.project(lon, lat),
                        p.project(lon + h, lat),
                        p.project(lon, lat + h),
                    );
                    // East by south: positive and near the area it has at the center.
                    let turn = (b[0] - a[0]) * (a[1] - c[1]) - (a[1] - b[1]) * (c[0] - a[0]);
                    let ratio = turn / (h * h * lat.to_radians().cos())
                        * (placement.factor[0] * placement.factor[1]).abs();
                    assert!((0.3..2.5).contains(&ratio), "{lon} {lat}: {ratio}");
                }
            }
            // No cut opposite the center, and one pole.
            for lat in [-60.0, 0.0, 45.0, 70.0, 85.0] {
                let far = lon0 + 180.0;
                let (a, b) = (p.project(far - 1e-6, lat), p.project(far + 1e-6, lat));
                assert!(near(a, b, 1.0), "{lat}: {a:?} {b:?}");
            }
            assert!(near(p.project(0.0, 90.0), p.project(130.0, 90.0), 1.0));
        }
    }

    #[test]
    fn a_placement_that_makes_no_cone_is_refused() {
        for bad in [
            WorldPlacement {
                parallels: [65.0, 37.0],
                ..ETS2
            },
            WorldPlacement {
                parallels: [0.0, 0.0],
                ..ETS2
            },
            WorldPlacement {
                origin: [f64::NAN, 15.0],
                ..ETS2
            },
            WorldPlacement {
                factor: [0.0, 1.7e-4],
                ..ETS2
            },
            WorldPlacement {
                offset: [f64::INFINITY, 0.0],
                ..ETS2
            },
        ] {
            assert!(WorldProjection::new(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn the_world_survives_being_written_and_read() {
        let world = World {
            land: vec![vec![
                vec![[-180.0, 10.5], [170.25, -3.01], [0.0, 90.0]],
                vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0]],
            ]],
            lakes: vec![vec![vec![[-5.57, 7.5], [-5.5, 7.5], [-5.5, 7.6]]]],
            borders: vec![Border {
                sides: ["deu".to_owned(), "pol".to_owned()],
                points: vec![[14.25, 53.9], [14.6, 52.0]],
            }],
        };
        let bytes = world.to_bytes().unwrap();
        assert_eq!(World::from_bytes(&bytes).unwrap(), world);
        // Damage is an error, never a panic.
        assert!(World::from_bytes(&bytes[..bytes.len() / 2]).is_err());
        assert!(World::from_bytes(b"nothing").is_err());
        let mut lie = GzEncoder::new(Vec::new(), Compression::fast());
        lie.write_all(b"CPWORLD2\xff\xff\xff\xff\x7f").unwrap();
        assert!(World::from_bytes(&lie.finish().unwrap()).is_err());
    }

    /// Whether the cell of 250 m at a real place is land.
    fn is_land(land: &WorldLand, p: &WorldProjection, lon: f64, lat: f64) -> bool {
        let [x, z] = p.project(lon, lat);
        land.cells([x - 125.0, z - 125.0], 250.0, 1, 1)[0]
    }

    #[test]
    fn the_built_in_world_has_land_sea_and_lakes_where_they_are() {
        let world = World::built_in();
        for placement in [ETS2, ATS] {
            let p = WorldProjection::new(placement).unwrap();
            let land = world.on(&p);
            for (name, lon, lat) in [
                ("Congo", 23.0, -2.0),
                ("Siberia", 100.0, 62.0),
                ("Brazil", -52.0, -10.0),
                ("Australia", 134.0, -25.0),
                ("Greenland", -40.0, 72.0),
                ("Antarctica", 60.0, -75.0),
                ("Kansas", -98.0, 38.5),
            ] {
                assert!(is_land(&land, &p, lon, lat), "{name}");
            }
            for (name, lon, lat) in [
                ("Atlantic", -35.0, 30.0),
                ("Caspian Sea", 50.5, 42.0),
                ("Lake Victoria", 33.0, -1.0),
                ("Lake Superior", -87.5, 47.7),
                ("Mediterranean", 18.0, 35.0),
                ("Arctic Ocean", 0.0, 88.0),
                ("Pacific", -150.0, 0.0),
            ] {
                assert!(!is_land(&land, &p, lon, lat), "{name}");
            }
        }
    }

    #[test]
    fn the_built_in_world_knows_what_lies_on_each_side_of_a_border() {
        let world = World::built_in();
        for (placement, border, left, right) in [
            // Poland, Germany; Nevada, California; Mexico, Texas.
            (ETS2, ["pol", "deu"], [19.0, 52.0], [10.0, 51.5]),
            (ATS, ["usnv", "usca"], [-116.5, 39.5], [-120.5, 37.5]),
            (ATS, ["mex", "usa"], [-103.0, 26.0], [-100.0, 32.0]),
        ] {
            let p = WorldProjection::new(placement).unwrap();
            let mut found = 0;
            for line in world.borders_on(&p) {
                let (Some(a), Some(b)) = (line.side_of(border[0]), line.side_of(border[1])) else {
                    continue;
                };
                // Both are on the side of the USA at a border of that.
                if a == b {
                    continue;
                }
                for (at, side) in [(left, a), (right, b)] {
                    let at = p.project(at[0], at[1]);
                    let (first, last) = (line.points[0], *line.points.last().unwrap());
                    // z goes south, so what is left of the line has a negative product.
                    let turn = (last[0] - first[0]) * (at[1] - first[1])
                        - (last[1] - first[1]) * (at[0] - first[0]);
                    assert_eq!(usize::from(turn > 0.0), side, "{border:?}");
                }
                found += 1;
            }
            assert!(found > 0, "{border:?}");
        }
        let states = |code: &str| {
            let of = |b: &&Border| b.side_of(code).is_some() && b.is_of_states();
            world.borders.iter().filter(of).count()
        };
        assert!(states("usks") >= 4);
        assert_eq!(states("deu"), 0);
        // Disputed ones are left out: here north of Crimea and in Kashmir, and one that
        // is not, in the Pyrenees.
        let near = |at: [f64; 2]| {
            (world.borders.iter().flat_map(|b| &b.points))
                .any(|p| (p[0] - at[0]).hypot(p[1] - at[1]) < 0.3)
        };
        assert!(!near([34.35, 46.06]) && !near([74.21, 34.0]));
        assert!(near([0.7, 42.7]));
    }

    #[test]
    fn land_cut_at_longitude_180_shows_no_crack() {
        let world = World::built_in();
        for placement in [ETS2, ATS] {
            let p = WorldProjection::new(placement).unwrap();
            let land = world.on(&p);
            // Chukotka and Antarctica cross it.
            for k in 0..200 {
                for lat in [66.5 + f64::from(k) * 0.01, -85.0 - f64::from(k) * 0.02] {
                    let [x, z] = p.project(180.0, lat);
                    let cells = land.cells([x - 500.0, z - 500.0], 100.0, 10, 10);
                    assert!(cells.iter().all(|c| *c), "a crack at latitude {lat}");
                }
            }
        }
    }

    #[test]
    fn the_projection_is_the_games_own_round_its_center_only() {
        let p = WorldProjection::new(ETS2).unwrap();
        let is_own = |lon: f64, lat: f64| p.is_own_at(p.project(lon, lat));
        // Berlin, Kuwait and Khartoum; Greenland, Beijing and the Congo.
        assert!(is_own(13.4, 52.5) && is_own(47.9, 29.4) && is_own(32.5, 15.6));
        assert!(!is_own(-40.0, 82.0) && !is_own(116.4, 39.9) && !is_own(15.0, 0.0));
    }
}
