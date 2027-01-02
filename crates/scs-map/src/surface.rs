//! The ground surfaces of a sector: terrain strips between two nodes and Bezier
//! patches, as grids of quads that each name their material.
//!
//! The game has no item for water. A river, a lake or a shore is such a surface
//! with a water material, so [`Sector::surfaces`] gives only the surfaces that hold
//! one of the materials asked for: a map has 400,000 others. [`Sector::ground`] gives
//! those others where the caller wants them, the ground beside the roads included, to
//! tell which water lies under the ground.

use std::collections::{HashMap, HashSet};

use crate::error::MapError;
use crate::geometry::{road_curve, road_curve_heights};
use crate::reader::Reader;
use crate::sector::{Detail, ITEM_HEADER, ItemKind, Node, Sector, quad_info, terrain_field};
use crate::terrain_def::TerrainProfile;

/// Where the body of an item begins, after its flags and view distance.
const BODY: usize = ITEM_HEADER + 5;
/// Where the box round an item is in its header: the least x, y, z, then two more
/// numbers, then the most x, y, z.
const BOX_LOW: usize = 0x0C;
const BOX_HIGH: usize = 0x20;
/// In the entry of a road in a `.data` file, from its uid: the size of the ground on
/// the right, and its quads. The left side follows, laid out the same.
const ROAD_SIZE: usize = 0x28;
const ROAD_QUADS: usize = 0x62;
/// From the end of the right side's quads to the size and the quads of the left.
const ROAD_LEFT_SIZE: usize = 0x18;
const ROAD_LEFT_QUADS: usize = 0x52;
/// In the body of a road, from its flags: profile and coefficient of the ground on
/// the right and on the left.
const ROAD_PROFILES: [usize; 2] = [0x51, 0x5D];

/// The quads of a surface, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Quads {
    pub cols: usize,
    pub rows: usize,
    /// Whether each quad has one of the materials asked for.
    pub wanted: Vec<bool>,
    /// Corners the map maker moved: row, column, and where the corner is from the
    /// surface's first node, `[east, up, south]` in meters.
    pub moved: Vec<(usize, usize, [f64; 3])>,
}

/// How the ground of a strip rises and falls beside the line between its nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slope {
    /// The token of the profile that gives the widths and heights of its columns.
    pub profile: u64,
    /// What the heights are multiplied by.
    pub coefficient: f64,
}

/// One side of a terrain strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripSide {
    /// On the right of the walk from the first node to the second.
    pub right: bool,
    /// How far it reaches from the line between the nodes, in meters.
    pub size: f64,
    /// At the first node and at the second; between them one goes over into the other.
    pub slopes: [Slope; 2],
    pub quads: Quads,
}

/// A ground surface as the sector has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// Terrain along the curve between two nodes.
    Strip {
        start: u64,
        end: u64,
        /// The look of the road the ground is beside: it begins at the road's edge.
        road: Option<u64>,
        sides: Vec<StripSide>,
    },
    /// A Bezier patch: 16 control points from its node, `[east, up, south]` in meters.
    Patch {
        node: u64,
        control: Box<[[f64; 3]; 16]>,
        quads: Quads,
    },
}

/// A surface placed in the world: the corners of its quads and which are wanted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceGrid {
    pub cols: usize,
    pub rows: usize,
    /// `(rows + 1) * (cols + 1)` corners, row by row, `[east, south]` in world meters.
    pub corners: Vec<[f64; 2]>,
    /// The height of each corner in meters.
    pub heights: Vec<f64>,
    /// `rows * cols` quads, row by row.
    pub wanted: Vec<bool>,
}

/// What the places of the corners of a surface depend on besides its nodes.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceDefs<'a> {
    pub profiles: &'a HashMap<u64, TerrainProfile>,
    /// How far the edges of a road of this look are from its middle, right and left.
    pub road_edges: &'a HashMap<u64, [f64; 2]>,
}

impl SurfaceGrid {
    /// The corner at the start of the row `row` and the column `col`.
    #[must_use]
    pub fn corner(&self, row: usize, col: usize) -> [f64; 2] {
        self.corners[row * (self.cols + 1) + col]
    }

    /// The height of that corner.
    #[must_use]
    pub fn height(&self, row: usize, col: usize) -> f64 {
        self.heights[row * (self.cols + 1) + col]
    }
}

impl Sector {
    /// The terrain strips and patches with a quad of one of the `materials`. `data`
    /// is the file this sector was parsed from.
    ///
    /// # Errors
    /// If `data` is not that file.
    pub fn surfaces(
        &self,
        data: &[u8],
        materials: &HashSet<u64>,
    ) -> Result<Vec<Surface>, MapError> {
        let r = Reader::new(data);
        let mut out = Vec::new();
        for item in &self.items {
            out.extend(surface(&r, self.version, item.kind, item.offset, &|m| {
                materials.contains(&m)
            })?);
        }
        Ok(out)
    }

    /// The ground: the terrain strips and patches, and the ground on both sides of the
    /// roads, with every quad wanted that has none of the `water` materials. Only items
    /// whose box, `[least x, y, z]` and `[most x, y, z]`, is one `near` wants. `data` is
    /// the file this sector was parsed from, and `sides` the `.data` file beside it,
    /// which holds the ground of its roads.
    ///
    /// # Errors
    /// If `data` or `sides` is not that file.
    pub fn ground(
        &self,
        data: &[u8],
        sides: Option<&[u8]>,
        water: &HashSet<u64>,
        near: &dyn Fn([f64; 3], [f64; 3]) -> bool,
    ) -> Result<Vec<Surface>, MapError> {
        let r = Reader::new(data);
        let is_ground = |material| !water.contains(&material);
        let mut out = Vec::new();
        // The entries of the roads are in the order of the roads.
        let mut searched = 0;
        for item in &self.items {
            let corner = |at: usize| -> Result<[f64; 3], MapError> {
                let at = item.offset + at;
                Ok([r.f32(at)?, r.f32(at + 4)?, r.f32(at + 8)?].map(f64::from))
            };
            if !matches!(
                item.kind,
                ItemKind::Terrain | ItemKind::BezierPatch | ItemKind::Road
            ) || !near(corner(BOX_LOW)?, corner(BOX_HIGH)?)
            {
                continue;
            }
            let Detail::Road(road) = &item.detail else {
                out.extend(surface(
                    &r,
                    self.version,
                    item.kind,
                    item.offset,
                    &is_ground,
                )?);
                continue;
            };
            let Some(sides) = sides else { continue };
            let Some(entry) = find(sides, &item.uid.to_le_bytes(), searched) else {
                continue;
            };
            searched = entry + 8;
            let body = item.offset + ITEM_HEADER;
            let slope = |at: usize| -> Result<[Slope; 2], MapError> {
                Ok([Slope {
                    profile: r.u64(body + at)?,
                    coefficient: f64::from(r.f32(body + at + 8)?),
                }; 2])
            };
            let r = Reader::new(sides);
            let (right, end) = quads(&r, entry + ROAD_QUADS, &is_ground)?;
            let (left, _) = quads(&r, end + ROAD_LEFT_QUADS, &is_ground)?;
            let mut found = Vec::new();
            for (quads, size_at, slopes, right) in [
                (right, entry + ROAD_SIZE, ROAD_PROFILES[0], true),
                (left, end + ROAD_LEFT_SIZE, ROAD_PROFILES[1], false),
            ] {
                let size = f64::from(r.u16(size_at)?) / 10.0;
                // A bridge has no ground beside it.
                if let (Some(quads), true) = (quads, size > 0.0) {
                    found.push(StripSide {
                        right,
                        size,
                        slopes: slope(slopes)?,
                        quads,
                    });
                }
            }
            if !found.is_empty() {
                out.push(Surface::Strip {
                    start: road.start_node,
                    end: road.end_node,
                    road: Some(road.look),
                    sides: found,
                });
            }
        }
        Ok(out)
    }
}

/// Where `what` is in `data` at `from` or after it, or else before it.
fn find(data: &[u8], what: &[u8; 8], from: usize) -> Option<usize> {
    let search = |part: &[u8]| part.windows(8).position(|at| at == what);
    let from = from.min(data.len());
    search(&data[from..])
        .map(|at| from + at)
        .or_else(|| search(&data[..from]))
}

/// The surface of the terrain or patch item at `offset`, if a quad of it has a
/// material that is asked for.
fn surface(
    r: &Reader<'_>,
    version: i32,
    kind: ItemKind,
    offset: usize,
    asked: &dyn Fn(u64) -> bool,
) -> Result<Option<Surface>, MapError> {
    let body = offset + BODY;
    match kind {
        ItemKind::Terrain => {
            let field = |at: usize| body + terrain_field(version, at);
            let quads_at = after_vegetation(r, field(0xEE))?;
            let (right, next) = quads(r, quads_at, asked)?;
            let (left, _) = quads(r, next, asked)?;
            let slope = |at: usize| -> Result<Slope, MapError> {
                Ok(Slope {
                    profile: r.u64(at)?,
                    coefficient: f64::from(r.f32(at + 8)?),
                })
            };
            let mut sides = Vec::new();
            for (found, at, on_right) in [(right, 0x52, true), (left, 0xA0, false)] {
                if let Some(quads) = found {
                    sides.push(StripSide {
                        right: on_right,
                        size: f64::from(r.u16(field(at))?) / 10.0,
                        slopes: [slope(field(at + 2))?, slope(field(at + 0x0E))?],
                        quads,
                    });
                }
            }
            if sides.is_empty() {
                return Ok(None);
            }
            Ok(Some(Surface::Strip {
                start: r.u64(body)?,
                end: r.u64(body + 8)?,
                road: None,
                sides,
            }))
        }
        ItemKind::BezierPatch => {
            let quads_at = after_vegetation(r, body + 0xF1)?;
            let (Some(quads), _) = quads(r, quads_at, asked)? else {
                return Ok(None);
            };
            let mut control = Box::new([[0.0; 3]; 16]);
            for (k, value) in control.as_flattened_mut().iter_mut().enumerate() {
                *value = f64::from(r.f32(body + 4 * k)?);
            }
            Ok(Some(Surface::Patch {
                node: r.u64(body + 0xC4)?,
                control,
                quads,
            }))
        }
        _ => Ok(None),
    }
}

/// Past the list of vegetation at `at`.
fn after_vegetation(r: &Reader<'_>, at: usize) -> Result<usize, MapError> {
    Ok(at + 4 + 0x14 * r.count(at, 0, 0x14)?)
}

/// The quad block at `at` if a quad of it has a material that is asked for, and
/// where the block ends.
fn quads(
    r: &Reader<'_>,
    at: usize,
    is_asked: &dyn Fn(u64) -> bool,
) -> Result<(Option<Quads>, usize), MapError> {
    let end = quad_info(r, at)?;
    let count = usize::from(r.u16(at)?);
    let mut asked = vec![false; count];
    for (k, asked) in asked.iter_mut().enumerate() {
        *asked = is_asked(r.u64(at + 2 + 0x0A * k)?);
    }
    if !asked.contains(&true) {
        return Ok((None, end));
    }
    let colors_at = at + 2 + 0x0A * count;
    let size_at = colors_at + 2 + 4 * usize::from(r.u16(colors_at)?);
    let (cols, rows) = (
        usize::from(r.u16(size_at)?),
        usize::from(r.u16(size_at + 2)?),
    );
    let stored = r.count(size_at + 4, 0, 4)?;
    if stored == 0 || stored != cols * rows {
        return Ok((None, end));
    }
    // A quad names two materials of 4 bits each, nearly always the same one. The first
    // counts.
    let wanted = (0..stored)
        .map(|k| {
            let material = usize::from(r.u8(size_at + 8 + 4 * k)? & 0x0F);
            Ok(asked.get(material).copied().unwrap_or(false))
        })
        .collect::<Result<Vec<bool>, MapError>>()?;
    if !wanted.contains(&true) {
        return Ok((None, end));
    }
    let moved_at = size_at + 8 + 4 * stored;
    let moved = (0..r.count(moved_at, 0, 0x10)?)
        .map(|k| {
            let p = moved_at + 4 + 0x10 * k;
            Ok((
                usize::from(r.u16(p)?),
                usize::from(r.u16(p + 2)?),
                [
                    f64::from(r.f32(p + 4)?),
                    f64::from(r.f32(p + 8)?),
                    f64::from(r.f32(p + 12)?),
                ],
            ))
        })
        .collect::<Result<Vec<_>, MapError>>()?;
    let quads = Quads {
        cols,
        rows,
        wanted,
        moved,
    };
    Ok((Some(quads), end))
}

impl Surface {
    /// The surface in the world: one grid for a patch, one for each side of a strip.
    /// A surface whose node is not in `nodes`, or with a corner that is not a number,
    /// gives nothing.
    #[must_use]
    pub fn grids(&self, nodes: &HashMap<u64, Node>, defs: SurfaceDefs<'_>) -> Vec<SurfaceGrid> {
        match self {
            Self::Strip {
                start,
                end,
                road,
                sides,
            } => {
                let (Some(start), Some(end)) = (nodes.get(start), nodes.get(end)) else {
                    return Vec::new();
                };
                // Without its look a road is a line.
                let edges =
                    road.map(|look| defs.road_edges.get(&look).copied().unwrap_or([0.0; 2]));
                sides
                    .iter()
                    .filter_map(|side| {
                        let edge = edges.map(|[right, left]| if side.right { right } else { left });
                        strip(start, end, side, edge, defs.profiles)
                    })
                    .collect()
            }
            Self::Patch {
                node,
                control,
                quads,
            } => nodes
                .get(node)
                .and_then(|node| {
                    grid(quads, node, |row, col| {
                        let down = bernstein(row as f64 / quads.rows as f64);
                        let across = bernstein(col as f64 / quads.cols as f64);
                        let mut at = node.position;
                        for (k, point) in control.iter().enumerate() {
                            let weight = down[k / 4] * across[k % 4];
                            for (at, point) in at.iter_mut().zip(point) {
                                *at += weight * point;
                            }
                        }
                        at
                    })
                })
                .into_iter()
                .collect(),
        }
    }
}

/// One side of a strip: rows across the curve between the nodes, each going out
/// from it in the direction the two nodes face, turned a quarter and blended. Beside a
/// road it begins at the `edge`, and the road itself is one more column before it.
fn strip(
    start: &Node,
    end: &Node,
    side: &StripSide,
    edge: Option<f64>,
    profiles: &HashMap<u64, TerrainProfile>,
) -> Option<SurfaceGrid> {
    let quads = &side.quads;
    let slopes = side
        .slopes
        .map(|s| (profiles.get(&s.profile), s.coefficient));
    // An end without a profile goes by that of the start.
    let [(first, _), (last, _)] = slopes;
    let slopes = [(first, slopes[0].1), (last.or(first), slopes[1].1)];
    let widths = first.map_or(&[][..], |p| p.widths.as_slice());
    let reach = columns(widths, quads.cols, side.size);
    let line = road_curve(start, end, quads.rows);
    let heights = road_curve_heights(start, end, quads.rows);
    let (from, to) = (start.forward(), end.forward());
    let sign = if side.right { 1.0 } else { -1.0 };
    let place = |row: usize, away: f64, rise: f64| {
        let along = row as f64 / quads.rows as f64;
        let facing = [0, 1].map(|k| from[k] * (1.0 - along) + to[k] * along);
        let out = sign * away / facing[0].hypot(facing[1]).max(1e-9);
        [
            line[row][0] - facing[1] * out,
            heights[row] + rise,
            line[row][1] + facing[0] * out,
        ]
    };
    let ground = grid(quads, start, |row, col| {
        let along = row as f64 / quads.rows as f64;
        let [a, b] = slopes.map(|(profile, by)| by * profile.map_or(0.0, |p| p.height(reach[col])));
        let rise = a * (1.0 - along) + b * along;
        place(row, edge.unwrap_or(0.0) + reach[col], rise)
    })?;
    if edge.is_none() {
        return Some(ground);
    }
    let mut whole = SurfaceGrid {
        cols: ground.cols + 1,
        rows: ground.rows,
        ..SurfaceGrid::default()
    };
    for row in 0..=ground.rows {
        let [x, y, z] = place(row, 0.0, 0.0);
        whole.corners.push([x, z]);
        whole.heights.push(y);
        let own = row * (ground.cols + 1)..(row + 1) * (ground.cols + 1);
        whole.corners.extend(&ground.corners[own.clone()]);
        whole.heights.extend(&ground.heights[own]);
        if row < ground.rows {
            whole.wanted.push(true);
            let own = row * ground.cols..(row + 1) * ground.cols;
            whole.wanted.extend(&ground.wanted[own]);
        }
    }
    Some(whole)
}

/// How far from the line each column of a strip begins, and where the last one
/// ends: a profile's last width goes on repeating, and the strip ends at `size`.
/// Without widths the columns are even.
fn columns(widths: &[f64], cols: usize, size: f64) -> Vec<f64> {
    let mut reach = Vec::with_capacity(cols + 1);
    let mut at = 0.0;
    for col in 0..cols {
        reach.push(f64::min(at, size));
        at += match widths.get(col).or(widths.last()) {
            Some(width) => *width,
            None => size / cols as f64,
        };
    }
    reach.push(size);
    reach
}

/// The weights of the four points of a cubic Bezier curve at `t`.
fn bernstein(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
}

/// The grid of `quads` with its corners where `at(row, column)` says, `[x, y, z]`, but
/// for the moved ones.
fn grid(quads: &Quads, first: &Node, at: impl Fn(usize, usize) -> [f64; 3]) -> Option<SurfaceGrid> {
    let (rows, cols) = (quads.rows, quads.cols);
    let mut corners = Vec::with_capacity((rows + 1) * (cols + 1));
    for row in 0..=rows {
        for col in 0..=cols {
            corners.push(at(row, col));
        }
    }
    for (row, col, from_node) in &quads.moved {
        // A few surfaces keep the corners of a larger size they once had.
        if *row <= rows && *col <= cols {
            corners[row * (cols + 1) + col] = [0, 1, 2].map(|k| first.position[k] + from_node[k]);
        }
    }
    corners
        .iter()
        .flatten()
        .all(|v| v.is_finite())
        .then(|| SurfaceGrid {
            cols,
            rows,
            corners: corners.iter().map(|[x, _, z]| [*x, *z]).collect(),
            heights: corners.iter().map(|[_, y, _]| *y).collect(),
            wanted: quads.wanted.clone(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(x: f64, z: f64) -> Node {
        // No rotation: it faces north, so its right is east.
        Node {
            uid: 1,
            position: [x, 0.0, z],
            rotation: [1.0, 0.0, 0.0, 0.0],
            flags: 0,
        }
    }

    fn all(cols: usize, rows: usize) -> Quads {
        Quads {
            cols,
            rows,
            wanted: vec![true; cols * rows],
            moved: Vec::new(),
        }
    }

    fn profile(widths: &[f64], heights: &[f64]) -> TerrainProfile {
        TerrainProfile {
            widths: widths.to_vec(),
            heights: heights.to_vec(),
        }
    }

    /// The same profile at both ends, as high as it is.
    fn even(profile: u64) -> [Slope; 2] {
        [Slope {
            profile,
            coefficient: 1.0,
        }; 2]
    }

    /// The grids with these profiles; the road 3 is 4 m wide on the right, 5 on the left.
    fn grids(
        surface: &Surface,
        nodes: &HashMap<u64, Node>,
        profiles: &HashMap<u64, TerrainProfile>,
    ) -> Vec<SurfaceGrid> {
        let road_edges = &HashMap::from([(3, [4.0, 5.0])]);
        surface.grids(
            nodes,
            SurfaceDefs {
                profiles,
                road_edges,
            },
        )
    }

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
    }

    #[test]
    fn a_strip_goes_out_from_the_line_between_its_nodes_by_the_widths_of_its_profile() {
        let nodes = HashMap::from([(1, node(100.0, 200.0)), (2, node(100.0, 100.0))]);
        let profiles = HashMap::from([(9, profile(&[2.0, 10.0], &[]))]);
        let side = |right| StripSide {
            right,
            size: 30.0,
            slopes: even(9),
            quads: all(4, 2),
        };
        let surface = Surface::Strip {
            start: 1,
            end: 2,
            road: None,
            sides: vec![side(true), side(false)],
        };
        let grids = super::tests::grids(&surface, &nodes, &profiles);
        assert_eq!(grids.len(), 2);
        // 2 m, then the last width again and again, and the strip's size at the end.
        for (col, reach) in [0.0, 2.0, 12.0, 22.0, 30.0].into_iter().enumerate() {
            assert!(near(grids[0].corner(0, col), [100.0 + reach, 200.0]));
            assert!(near(grids[1].corner(0, col), [100.0 - reach, 200.0]));
            assert!(near(grids[0].corner(1, col), [100.0 + reach, 150.0]));
            assert!(near(grids[0].corner(2, col), [100.0 + reach, 100.0]));
        }
    }

    #[test]
    fn a_moved_corner_is_where_it_says_from_the_first_node() {
        let nodes = HashMap::from([(1, node(100.0, 200.0)), (2, node(100.0, 100.0))]);
        let mut quads = all(1, 1);
        // The second is outside the grid and does nothing.
        quads.moved = vec![(1, 1, [50.0, 8.0, -130.0]), (7, 0, [1.0; 3])];
        let surface = Surface::Strip {
            start: 1,
            end: 2,
            road: None,
            sides: vec![StripSide {
                right: true,
                size: 30.0,
                slopes: even(0),
                quads,
            }],
        };
        let grid = &grids(&surface, &nodes, &HashMap::new())[0];
        assert!(near(grid.corner(1, 1), [150.0, 70.0]));
        assert_eq!((grid.height(1, 1), grid.height(0, 1)), (8.0, 0.0));
        assert!(near(grid.corner(0, 1), [130.0, 200.0]));
    }

    #[test]
    fn a_patch_ends_on_its_corner_control_points() {
        let mut control = [[0.0; 3]; 16];
        for (k, point) in control.iter_mut().enumerate() {
            *point = [(k % 4) as f64 * 10.0, 3.0, (k / 4) as f64 * 20.0];
        }
        let surface = Surface::Patch {
            node: 1,
            control: Box::new(control),
            quads: all(3, 2),
        };
        let grid = &grids(
            &surface,
            &HashMap::from([(1, node(5.0, 7.0))]),
            &HashMap::new(),
        )[0];
        assert!(near(grid.corner(0, 0), [5.0, 7.0]));
        assert!(near(grid.corner(0, 3), [35.0, 7.0]));
        assert!(near(grid.corner(2, 0), [5.0, 67.0]));
        assert!(near(grid.corner(1, 3), [35.0, 37.0]));
        assert!(
            grid.heights
                .iter()
                .all(|height| (height - 3.0).abs() < 1e-9)
        );
    }

    #[test]
    fn a_surface_without_its_node_or_with_a_corner_that_is_no_number_is_left_out() {
        let patch = |x: f64| Surface::Patch {
            node: 1,
            control: Box::new([[x, 0.0, 0.0]; 16]),
            quads: all(1, 1),
        };
        let nodes = HashMap::from([(1, node(0.0, 0.0))]);
        assert!(grids(&patch(1.0), &HashMap::new(), &HashMap::new()).is_empty());
        assert!(grids(&patch(f64::NAN), &nodes, &HashMap::new()).is_empty());
        assert_eq!(grids(&patch(1.0), &nodes, &HashMap::new()).len(), 1);
    }

    #[test]
    fn the_ground_beside_a_road_begins_at_its_edge_and_the_road_is_a_column() {
        let nodes = HashMap::from([(1, node(100.0, 200.0)), (2, node(100.0, 100.0))]);
        let profiles = HashMap::from([(9, profile(&[10.0], &[0.0, -2.0]))]);
        let side = |right, coefficient| StripSide {
            right,
            size: 10.0,
            slopes: [
                Slope {
                    profile: 9,
                    coefficient,
                },
                // Without a profile this end goes by that of the start.
                Slope {
                    profile: 0,
                    coefficient: 3.0,
                },
            ],
            quads: all(1, 1),
        };
        let road = Surface::Strip {
            start: 1,
            end: 2,
            road: Some(3),
            sides: vec![side(true, 1.0), side(false, 1.0)],
        };
        let grids = grids(&road, &nodes, &profiles);
        for (grid, edge, away) in [(&grids[0], 104.0, 114.0), (&grids[1], 95.0, 85.0)] {
            assert_eq!((grid.cols, grid.wanted.len()), (2, 2));
            assert!(near(grid.corner(0, 0), [100.0, 200.0]));
            assert!(near(grid.corner(0, 1), [edge, 200.0]));
            assert!(near(grid.corner(1, 2), [away, 100.0]));
            assert_eq!(grid.heights, [0.0, 0.0, -2.0, 0.0, 0.0, -6.0]);
        }
    }
}
