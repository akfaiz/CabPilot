//! The borders a picture has drawn on it.
//!
//! The pictures of ETS2 and of its map mods have their countries parted by thin lines in
//! another color than the land. What is between the lines is a country, and which one say the
//! places of the map whose country is known. So the lines are followed where two countries
//! meet, and the player sees the borders where the game's own map has them.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::pieces::Labels;
use super::{Backdrop, Bitmap, Window, same_sea_color};
use crate::vtiler::simplify;
use crate::world::Border;
use rayon::prelude::*;

/// The cells the lines are followed in are about so large, in game meters: a line is 140
/// wide in ETS2.
const CELL_M: f64 = 60.0;
/// The most cells there may be: a damaged file must not fill the memory.
const MOST_CELLS: usize = 150_000_000;
/// How far past the outermost place borders are followed, in meters.
const MARGIN_M: f64 = 20_000.0;
/// A piece of land of fewer pixels is a part of the line: a speck in it, or the inside of a
/// letter.
const MIN_PIXELS: usize = 150;
/// So is a piece that is nowhere broader than twice this, such as the rim outside the outline of
/// a coast, where its color fades to that of the sea: at most this share of its pixels is that
/// far from its edge.
const RIM_REACH: usize = 2;
const RIM_BROAD: f64 = 0.05;
/// Fewer places do not say what country a piece of land is, or whether a country is where the
/// picture has it: a road may run over the line for a while.
const MIN_PLACES: usize = 30;
/// The least share of its places a country has on its own land, if the picture has it right.
/// Britain, which the game draws larger than its picture, has 0.84, and the least of those
/// that fit 0.92.
const MIN_RIGHT: f64 = 0.88;
/// A place at sea so near its own country is on its land: towns are off the coast by that.
const OFF_COAST_M: f64 = 500.0;
/// Places nearer each other than this are one when the country beside a line is looked for.
const SAME_PLACE_M: f64 = 1000.0;
/// The colors of the land are looked for in every so many pixels each way.
const SAMPLE_EVERY: usize = 16;
/// A color of the land is that of at least this share of it,
const SHADE_SHARE: f64 = 0.01;
/// and as far as this to all four sides of at least this share of its pixels. A line is four
/// pixels wide on the pictures looked at.
const SHADE_REACH: usize = 5;
const SHADE_BROAD: f64 = 0.2;
/// How many points to each side a point of a line is smoothed over.
const SMOOTH_OVER: usize = 2;

/// What a cell is a part of. Countries come after these.
const LINE: u16 = 0;
const SEA: u16 = 1;
const UNKNOWN: u16 = 2;
const COUNTRIES: u16 = 3;

/// The borders of a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnBorders {
    /// Those between two countries. A country that no place says the code of has an empty one.
    pub borders: Vec<Border>,
    /// The countries that lie elsewhere on the picture than their roads on the map, in order.
    /// None of the borders is theirs.
    pub elsewhere: Vec<String>,
    /// Pairs of countries that the picture has no border between, as it may for one that is
    /// disputed.
    pub undivided: Vec<[String; 2]>,
}

/// The cells, and where they are on the picture.
struct Cells {
    /// The pixel of the window at the corner of the first.
    first: [usize; 2],
    /// The pixels to a cell.
    side: usize,
    size: [usize; 2],
    of: Vec<u16>,
}

impl Cells {
    fn at(&self, pixel: (f64, f64)) -> Option<u16> {
        let [i, j] = [(pixel.0, 0), (pixel.1, 1)]
            .map(|(v, k)| ((v - self.first[k] as f64) / self.side as f64).floor());
        (i >= 0.0 && j >= 0.0 && i < self.size[0] as f64 && j < self.size[1] as f64)
            .then(|| self.of[j as usize * self.size[0] + i as usize])
    }

    /// Gives the cells of the lines to what is nearest to them, step by step from all sides.
    fn close_lines(&mut self) {
        let [nx, nz] = self.size;
        let beside = |k: usize| {
            let (i, j) = (k % nx, k / nx);
            [
                (i > 0).then(|| k - 1),
                (i + 1 < nx).then(|| k + 1),
                (j > 0).then(|| k - nx),
                (j + 1 < nz).then(|| k + nx),
            ]
            .into_iter()
            .flatten()
        };
        let mut edge: Vec<usize> = (0..self.of.len())
            .filter(|k| self.of[*k] == LINE && beside(*k).any(|n| self.of[n] != LINE))
            .collect();
        while !edge.is_empty() {
            // All of a step at once, or the first side would take the whole line.
            let taken: Vec<(usize, u16)> = edge
                .iter()
                .filter(|k| self.of[**k] == LINE)
                .filter_map(|k| Some((*k, beside(*k).map(|n| self.of[n]).find(|n| *n != LINE)?)))
                .collect();
            for (k, of) in &taken {
                self.of[*k] = *of;
            }
            edge = taken
                .iter()
                .flat_map(|(k, _)| beside(*k))
                .filter(|k| self.of[*k] == LINE)
                .collect();
            edge.sort_unstable();
            edge.dedup();
        }
    }

    /// The lines between two countries: what lies left and right of each, and the corners of
    /// the cells it goes along.
    fn lines(&self) -> Vec<([u16; 2], Vec<[usize; 2]>)> {
        let [nx, nz] = self.size;
        let is_border = |a: u16, b: u16| a != b && a >= UNKNOWN && b >= UNKNOWN;
        // The sides of cells by the two that meet there, each from corner to corner with the
        // first of the two on its left.
        let mut sides: BTreeMap<[u16; 2], Vec<[[usize; 2]; 2]>> = BTreeMap::new();
        let mut add = |left: u16, right: u16, from: [usize; 2], to: [usize; 2]| {
            if left < right {
                sides.entry([left, right]).or_default().push([from, to]);
            } else {
                sides.entry([right, left]).or_default().push([to, from]);
            }
        };
        for j in 0..nz {
            for i in 0..nx {
                let here = self.of[j * nx + i];
                if here < UNKNOWN {
                    continue;
                }
                if i + 1 < nx && is_border(here, self.of[j * nx + i + 1]) {
                    // Going south, the east is on the left.
                    add(self.of[j * nx + i + 1], here, [i + 1, j], [i + 1, j + 1]);
                }
                if j + 1 < nz && is_border(here, self.of[(j + 1) * nx + i]) {
                    // Going east, the north is on the left.
                    add(here, self.of[(j + 1) * nx + i], [i, j + 1], [i + 1, j + 1]);
                }
            }
        }
        let mut lines = Vec::new();
        for (pair, sides) in sides {
            let mut from: HashMap<[usize; 2], Vec<usize>> = HashMap::new();
            let mut into: HashMap<[usize; 2], usize> = HashMap::new();
            for (k, [a, b]) in sides.iter().enumerate() {
                from.entry(*a).or_default().push(k);
                *into.entry(*b).or_default() += 1;
            }
            let goes_on = |at: &[usize; 2]| {
                from.get(at).is_some_and(|next| next.len() == 1) && into.get(at) == Some(&1)
            };
            let mut used = vec![false; sides.len()];
            // First the lines with ends, then the rings.
            for rings in [false, true] {
                for start in 0..sides.len() {
                    if used[start] || (!rings && goes_on(&sides[start][0])) {
                        continue;
                    }
                    let mut line = vec![sides[start][0]];
                    let mut next = Some(start);
                    while let Some(k) = next.filter(|k| !used[*k]) {
                        used[k] = true;
                        let end = sides[k][1];
                        line.push(end);
                        next = goes_on(&end).then(|| from[&end][0]);
                    }
                    lines.push((pair, line));
                }
            }
        }
        lines
    }
}

impl Backdrop {
    /// The borders drawn on the part of the picture that `window` has, before any of its land
    /// was moved. The `places` are on the map, each with the code of its country. `None` if
    /// the picture has no borders, or others than those of the map.
    #[must_use]
    pub fn drawn_borders(
        &self,
        window: &Window,
        places: &[([f64; 2], &str)],
    ) -> Option<DrawnBorders> {
        let mut codes: Vec<&str> = places.iter().map(|(_, code)| *code).collect();
        codes.sort_unstable();
        codes.dedup();
        if codes.len() < 2 || codes.len() > usize::from(u16::MAX - COUNTRIES) {
            return None;
        }
        let country = |code: &str| codes.binary_search(&code).ok();

        let (labels, pieces) = Labels::new(&self.plain_land(window)?);
        let broad = labels.broad_pixels(pieces.len(), RIM_REACH);
        let pixel = |at: [f64; 2]| {
            let (x, z) = window.pixel_of(at[0], at[1]);
            (x >= 0.0 && z >= 0.0 && x < window.size[0] as f64 && z < window.size[1] as f64)
                .then_some((x as usize, z as usize))
        };
        let mut votes: HashMap<u32, BTreeMap<usize, usize>> = HashMap::new();
        for (at, code) in places {
            let piece = pixel(*at).map_or(0, |(x, z)| labels.at(x, z));
            if let (true, Some(country)) = (piece != 0, country(code)) {
                *votes.entry(piece).or_default().entry(country).or_default() += 1;
            }
        }
        let of_piece: Vec<u16> = (1..)
            .zip(pieces.iter().zip(broad))
            .map(|(id, (piece, broad))| {
                let is_rim = (broad as f64) < RIM_BROAD * piece.pixels as f64;
                if piece.pixels < MIN_PIXELS || is_rim {
                    return LINE;
                }
                let votes = votes.get(&id).into_iter().flatten();
                let most = votes.max_by_key(|(_, n)| **n);
                match most {
                    Some((country, n)) if *n >= MIN_PLACES => COUNTRIES + *country as u16,
                    _ => UNKNOWN,
                }
            })
            .collect();

        let mut cells = window.cells_round(places)?;
        let side = cells.side;
        for j in 0..cells.size[1] {
            let y = cells.first[1] + j * side + side / 2;
            let row = &mut cells.of[j * cells.size[0]..][..cells.size[0]];
            for (i, of) in row.iter_mut().enumerate() {
                let x = cells.first[0] + i * side + side / 2;
                *of = match labels.at(x, y) {
                    0 if !window.land.get(x, y) => SEA,
                    0 => LINE,
                    piece => of_piece[piece as usize - 1],
                };
            }
        }
        cells.close_lines();

        // On whose land the places of each country are.
        let mut on_land: Vec<BTreeMap<usize, usize>> = vec![BTreeMap::new(); codes.len()];
        let mut all = vec![0_usize; codes.len()];
        for (at, code) in places {
            let Some(own) = country(code) else { continue };
            all[own] += 1;
            let of = match cells.at(window.pixel_of(at[0], at[1])) {
                Some(SEA) if window.is_off_coast(&cells, *at, COUNTRIES + own as u16) => Some(own),
                Some(of) => of.checked_sub(COUNTRIES).map(usize::from),
                None => None,
            };
            if let Some(of) = of {
                *on_land[own].entry(of).or_default() += 1;
            }
        }
        // The country whose land has most of the places of another: itself, if it is right.
        let host: Vec<Option<usize>> = (0..codes.len())
            .map(|own| {
                let share = |of: usize| {
                    *on_land[own].get(&of).unwrap_or(&0) as f64 / all[own].max(1) as f64
                };
                if share(own) >= MIN_RIGHT {
                    return Some(own);
                }
                (0..codes.len()).find(|of| *of != own && share(*of) > 0.5)
            })
            .collect();
        let is_right = |own: usize| host[own] == Some(own);
        let known: Vec<usize> = (0..codes.len()).filter(|k| all[*k] >= MIN_PLACES).collect();
        let placed = known.iter().filter(|k| is_right(**k)).count();
        if placed < 2 || placed * 2 < known.len() {
            return None;
        }

        // The places on the land of a country that has others on it too, by that country.
        let mut shared: BTreeMap<usize, Vec<([f64; 2], usize)>> = BTreeMap::new();
        for guest in known.iter().copied().filter(|k| !is_right(*k)) {
            if let Some(of) = host[guest].filter(|of| is_right(*of)) {
                shared.entry(of).or_default();
            }
        }
        let mut seen = HashSet::new();
        for (at, code) in places {
            let Some(own) = country(code) else { continue };
            let Some(places) = host[own].and_then(|of| shared.get_mut(&of)) else {
                continue;
            };
            if seen.insert((own, at.map(|v| (v / SAME_PLACE_M).floor() as i64))) {
                places.push((*at, own));
            }
        }

        let country_of = |of: u16| of.checked_sub(COUNTRIES).map(usize::from);
        let mut borders = Vec::new();
        for (pair, line) in cells.lines() {
            let pair = pair.map(country_of);
            if pair.iter().flatten().any(|of| !is_right(*of)) {
                continue;
            }
            let points = window.smooth_line(&cells, &line);
            // Which of the countries on shared land a piece of the line is the border of.
            let beside = |piece: &[[f64; 2]]| {
                let middle = [0, 1].map(|k| f64::midpoint(piece[0][k], piece[1][k]));
                let far = |at: &[f64; 2]| (at[0] - middle[0]).hypot(at[1] - middle[1]);
                pair.map(|of| {
                    let places = of.and_then(|of| shared.get(&of))?;
                    let nearest = places.iter().min_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
                    nearest.map(|(_, own)| *own)
                })
            };
            let pieces: Vec<_> = points.windows(2).map(beside).collect();
            let mut from = 0;
            for same in pieces.chunk_by(|a, b| a == b) {
                let sides = [0, 1].map(|k| {
                    let of = same[0][k].or(pair[k]);
                    of.map_or_else(String::new, |of| codes[of].to_owned())
                });
                borders.push(Border {
                    sides,
                    points: points[from..=from + same.len()].to_vec(),
                });
                from += same.len();
            }
        }
        let name = |k: usize| codes[k].to_owned();
        let mut undivided = Vec::new();
        for a in 0..codes.len() {
            for b in a + 1..codes.len() {
                if host[a].is_some_and(|of| is_right(of) && host[b] == Some(of)) {
                    undivided.push([name(a), name(b)]);
                }
            }
        }
        let elsewhere = (0..codes.len())
            .filter(|k| !host[*k].is_some_and(is_right))
            .map(name)
            .collect();
        Some(DrawnBorders {
            borders,
            elsewhere,
            undivided,
        })
    }

    /// The land of the window in the colors of the land: the lines drawn on it are in another.
    fn plain_land(&self, window: &Window) -> Option<Bitmap> {
        let [w, h] = window.size;
        let [x0, y0] = window.first.map(|v| v as usize);
        let shades = self.shades(window)?;
        // From the darkest to the lightest: where two meet there are some in between.
        let range = [0, 1, 2].map(|k| {
            let values = || shades.iter().map(|shade| shade[k]);
            (values().min(), values().max())
        });
        let low = range.map(|(low, _)| low.unwrap_or(0));
        let high = range.map(|(_, high)| high.unwrap_or(0));
        let is_shade = |color: [u8; 3]| {
            same_sea_color(color, [0, 1, 2].map(|k| color[k].clamp(low[k], high[k])))
        };
        let mut plain = Bitmap::new(w, h);
        plain.rows_mut().enumerate().for_each(|(y, row)| {
            self.pixels_in_row(y0 + y, x0..x0 + w, &is_shade, row, 0);
            for (shade, land) in row.iter_mut().zip(window.land.row(y)) {
                *shade &= land;
            }
        });
        Some(plain)
    }

    /// The colors of the land of the window: the one most of it has, and the others that
    /// cover it broadly, as deserts and woods do on some pictures.
    fn shades(&self, window: &Window) -> Option<Vec<[u8; 3]>> {
        let [w, h] = window.size;
        let [x0, y0] = window.first.map(|v| v as usize);
        // How many pixels have each color, and round how many of them it goes on.
        let mut colors: HashMap<[u8; 3], [usize; 2]> = HashMap::new();
        let inside = |size: usize| SHADE_REACH..size.saturating_sub(SHADE_REACH);
        for y in inside(h).step_by(SAMPLE_EVERY) {
            for x in inside(w).step_by(SAMPLE_EVERY) {
                if !window.land.get(x, y) {
                    continue;
                }
                let color = self.pixel(x0 + x, y0 + y);
                let is_same = |x: usize, y: usize| self.pixel(x0 + x, y0 + y) == color;
                let is_broad = is_same(x - SHADE_REACH, y)
                    && is_same(x + SHADE_REACH, y)
                    && is_same(x, y - SHADE_REACH)
                    && is_same(x, y + SHADE_REACH);
                let [all, broad] = colors.entry(color).or_default();
                *all += 1;
                *broad += usize::from(is_broad);
            }
        }
        let land: usize = colors.values().map(|[all, _]| all).sum();
        let (most, _) = colors
            .iter()
            .max_by_key(|(color, [all, _])| (*all, **color))?;
        let is_shade = |color: &[u8; 3], [all, broad]: [usize; 2]| {
            color == most
                || (all as f64 >= SHADE_SHARE * land as f64
                    && broad as f64 >= SHADE_BROAD * all as f64)
        };
        let shades = (colors.iter()).filter(|(color, counts)| is_shade(color, **counts));
        Some(shades.map(|(color, _)| *color).collect())
    }
}

impl Window {
    /// Cells for the part of the window round the places, all of a line yet.
    fn cells_round(&self, places: &[([f64; 2], &str)]) -> Option<Cells> {
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (at, _) in places {
            for k in 0..2 {
                low[k] = low[k].min(at[k] - MARGIN_M);
                high[k] = high[k].max(at[k] + MARGIN_M);
            }
        }
        let inside = |(x, z): (f64, f64)| {
            [(x, 0), (z, 1)].map(|(v, k)| v.clamp(0.0, self.size[k] as f64) as usize)
        };
        let first = inside(self.pixel_of(low[0], low[1]));
        let last = inside(self.pixel_of(high[0], high[1]));
        let mut side = ((CELL_M / self.per_pixel[0]).round() as usize).max(1);
        let size = |side: usize| [0, 1].map(|k| last[k].saturating_sub(first[k]) / side);
        while size(side)[0].saturating_mul(size(side)[1]) > MOST_CELLS {
            side += 1;
        }
        let size = size(side);
        (size[0] > 0 && size[1] > 0).then(|| Cells {
            first,
            side,
            size,
            of: vec![LINE; size[0] * size[1]],
        })
    }

    /// Whether a place at sea has the land of its own country near it.
    fn is_off_coast(&self, cells: &Cells, at: [f64; 2], own: u16) -> bool {
        let steps = (OFF_COAST_M / CELL_M) as i32;
        (-steps..=steps).any(|j| {
            (-steps..=steps).any(|i| {
                let [x, z] = [at[0] + f64::from(i) * CELL_M, at[1] + f64::from(j) * CELL_M];
                cells.at(self.pixel_of(x, z)) == Some(own)
            })
        })
    }

    /// A line along the corners of cells in game meters, without their steps.
    fn smooth_line(&self, cells: &Cells, line: &[[usize; 2]]) -> Vec<[f64; 2]> {
        let at = |corner: &[usize; 2]| {
            let [x, z] = [0, 1].map(|k| (cells.first[k] + corner[k] * cells.side) as f64);
            self.position_of(x, z)
        };
        let points: Vec<[f64; 2]> = line.iter().map(at).collect();
        let last = points.len() - 1;
        let smooth: Vec<[f64; 2]> = (0..=last)
            .map(|n| {
                // The ends stay, where lines meet.
                let over = SMOOTH_OVER.min(n).min(last - n);
                let near = &points[n - over..=n + over];
                [0, 1].map(|k| near.iter().map(|p| p[k]).sum::<f64>() / near.len() as f64)
            })
            .collect();
        simplify(&smooth, self.per_pixel[0] * cells.side as f64 / 4.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Placement;
    use super::*;

    const LAND: [u8; 3] = [54, 54, 54];
    const DRAWN: [u8; 3] = [138, 137, 138];

    /// A picture of 400 x 400 pixels, 50 m each, round the middle of the map, with sea along
    /// its edge. `color` says what is at a place in meters, east and south.
    fn backdrop(color: impl Fn(f64, f64) -> [u8; 3]) -> Backdrop {
        let mut rgba = Vec::new();
        for y in 0..400 {
            for x in 0..400 {
                let at = |v: i32| (f64::from(v) + 0.5) * 50.0 - 10_000.0;
                let is_sea = at(x).abs().max(at(y).abs()) > 9000.0;
                let [r, g, b] = if is_sea { [0; 3] } else { color(at(x), at(y)) };
                rgba.extend([r, g, b, 255]);
            }
        }
        let placement = Placement {
            center: [0.0; 2],
            size_m: [20_000.0; 2],
        };
        Backdrop::from_rgba(400, 400, rgba, placement).unwrap()
    }

    fn places(x: f64, z: f64, code: &str) -> Vec<([f64; 2], &str)> {
        (0..40)
            .map(|k| ([x + f64::from(k) * 20.0, z], code))
            .collect()
    }

    fn drawn(picture: &Backdrop, places: &[([f64; 2], &str)]) -> Option<DrawnBorders> {
        let window = picture.window([-8000.0; 2], [8000.0; 2], 1.0e6).unwrap();
        picture.drawn_borders(&window, places)
    }

    /// Three countries: one in the west, two in the east.
    fn three(x: f64, z: f64) -> [u8; 3] {
        let is_line = (x - 1000.0).abs() < 75.0 || (x > 1000.0 && (z + 2000.0).abs() < 75.0);
        if is_line { DRAWN } else { LAND }
    }

    #[test]
    fn the_lines_between_countries_are_found_with_what_lies_beside_them() {
        let places = [
            places(-5000.0, 0.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            places(4000.0, 5000.0, "sou"),
        ]
        .concat();
        let found = drawn(&backdrop(three), &places).unwrap();
        assert!(found.elsewhere.is_empty() && found.undivided.is_empty());
        assert_eq!(found.borders.len(), 3);
        for border in &found.borders {
            let [a, b] = [border.points[0], *border.points.last().unwrap()];
            let of = |code: &str| border.side_of(code);
            // The line is in the middle of the one drawn, and straight.
            if of("wes").is_some() {
                assert!(border.points.iter().all(|p| (p[0] - 1000.0).abs() <= 75.0));
                // Going south the west is on the right.
                let south = b[1] > a[1];
                assert_eq!(of("wes"), Some(usize::from(south)));
                assert!((a[1].abs().max(b[1].abs()) - 9000.0).abs() < 200.0);
            } else {
                assert!(border.points.iter().all(|p| (p[1] + 2000.0).abs() <= 75.0));
                let east = b[0] > a[0];
                assert_eq!(of("nor"), Some(usize::from(!east)));
            }
            assert!(border.points.len() < 12, "{}", border.points.len());
        }
    }

    #[test]
    fn a_country_without_roads_has_a_border_too_and_no_code() {
        let places = [
            places(-5000.0, 0.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            // A few over the line do not make the land theirs.
            places(4000.0, 5000.0, "nor")[..10].to_vec(),
        ]
        .concat();
        let places = [places.as_slice(), &[([4000.0, -6000.0], "nor"); 60]].concat();
        let found = drawn(&backdrop(three), &places).unwrap();
        let mut sides: Vec<_> = found.borders.iter().map(|b| b.sides.clone()).collect();
        sides.sort();
        let pair = |a: &str, b: &str| [a.to_owned(), b.to_owned()];
        assert_eq!(
            sides,
            [pair("", "nor"), pair("", "wes"), pair("nor", "wes")]
        );
    }

    #[test]
    fn a_country_the_picture_has_as_a_part_of_another_keeps_its_borders_with_the_rest() {
        let places = [
            places(-1000.0, -4000.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            places(4000.0, 5000.0, "sou"),
            places(-1000.0, 6000.0, "part")[..35].to_vec(),
        ]
        .concat();
        let found = drawn(&backdrop(three), &places).unwrap();
        assert_eq!(found.undivided, [["part".to_owned(), "wes".to_owned()]]);
        assert!(found.elsewhere.is_empty());
        let between = |a: &str, b: &str| {
            let is_it =
                |border: &&Border| border.side_of(a).is_some() && border.side_of(b).is_some();
            found.borders.iter().filter(is_it).count()
        };
        assert_eq!(between("nor", "wes"), 1);
        assert_eq!(between("part", "sou"), 1);
        assert_eq!(between("part", "wes") + between("part", "nor"), 0);
    }

    #[test]
    fn a_country_off_its_land_is_elsewhere_unless_it_is_only_off_the_coast() {
        let inland = [
            places(-5000.0, 0.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            places(4000.0, 5000.0, "sou"),
        ]
        .concat();
        let coast = [inland.clone(), places(4000.0, 9300.0, "sou")].concat();
        let found = drawn(&backdrop(three), &coast).unwrap();
        assert!(found.elsewhere.is_empty());
        let sea = [inland, places(4000.0, 9800.0, "sou")].concat();
        let found = drawn(&backdrop(three), &sea).unwrap();
        assert_eq!(found.elsewhere, ["sou"]);
        assert_eq!(found.borders.len(), 1);
    }

    #[test]
    fn a_picture_without_borders_gives_none() {
        let places = [
            places(-5000.0, 0.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            places(4000.0, 5000.0, "sou"),
        ]
        .concat();
        assert_eq!(drawn(&backdrop(|_, _| LAND), &places), None);
        // Dashes part nothing.
        let dashed = |x: f64, z: f64| {
            if z.rem_euclid(1000.0) < 500.0 {
                three(x, 0.0)
            } else {
                LAND
            }
        };
        assert_eq!(drawn(&backdrop(dashed), &places), None);
        assert_eq!(drawn(&backdrop(three), &places[..40]), None);
    }

    #[test]
    fn land_of_several_colors_is_land_and_the_rim_of_a_coast_is_no_country() {
        let places = [
            places(-5000.0, 0.0, "wes"),
            places(4000.0, -5000.0, "nor"),
            places(4000.0, 5000.0, "sou"),
        ]
        .concat();
        // Deserts in the west and the south, an outline round the coast, and outside that a rim
        // as dark as some of the land.
        let picture = backdrop(|x, z| {
            let out = x.abs().max(z.abs());
            if out > 8900.0 {
                [30; 3]
            } else if out > 8700.0 || three(x, z) == DRAWN {
                DRAWN
            } else if x < -3000.0 || z > 4000.0 {
                [30; 3]
            } else {
                LAND
            }
        });
        let found = drawn(&picture, &places).unwrap();
        let mut sides: Vec<_> = found.borders.iter().map(|b| b.sides.clone()).collect();
        sides.iter_mut().for_each(|pair| pair.sort());
        sides.sort();
        let pair = |a: &str, b: &str| [a.to_owned(), b.to_owned()];
        assert_eq!(
            sides,
            [pair("nor", "sou"), pair("nor", "wes"), pair("sou", "wes")]
        );
    }
}
