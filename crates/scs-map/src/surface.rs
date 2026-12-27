//! The ground surfaces of a sector: terrain strips between two nodes and Bezier
//! patches, as grids of quads that each name their material.
//!
//! The game has no item for water. A river, a lake or a shore is such a surface
//! with a water material, so [`Sector::surfaces`] gives only the surfaces that hold
//! one of the materials asked for: a map has 400,000 others.

use std::collections::{HashMap, HashSet};

use crate::error::MapError;
use crate::geometry::road_curve;
use crate::reader::Reader;
use crate::sector::{ITEM_HEADER, ItemKind, Node, Sector, quad_info};

/// Where the body of an item begins, after its flags and view distance.
const BODY: usize = ITEM_HEADER + 5;

/// The quads of a surface, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Quads {
    pub cols: usize,
    pub rows: usize,
    /// Whether each quad has one of the materials asked for.
    pub wanted: Vec<bool>,
    /// Corners the map maker moved: row, column, and where the corner is from the
    /// surface's first node, `[east, south]` in meters.
    pub moved: Vec<(usize, usize, [f64; 2])>,
}

/// One side of a terrain strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripSide {
    /// On the right of the walk from the first node to the second.
    pub right: bool,
    /// How far it reaches from the line between the nodes, in meters.
    pub size: f64,
    /// The token of the profile that gives the widths of its columns.
    pub profile: u64,
    pub quads: Quads,
}

/// A ground surface as the sector has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// Terrain along the curve between two nodes.
    Strip {
        start: u64,
        end: u64,
        sides: Vec<StripSide>,
    },
    /// A Bezier patch: 16 control points from its node, `[east, south]` in meters.
    Patch {
        node: u64,
        control: Box<[[f64; 2]; 16]>,
        quads: Quads,
    },
}

/// A surface placed in the world: the corners of its quads and which are wanted.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceGrid {
    pub cols: usize,
    pub rows: usize,
    /// `(rows + 1) * (cols + 1)` corners, row by row, `[east, south]` in world meters.
    pub corners: Vec<[f64; 2]>,
    /// `rows * cols` quads, row by row.
    pub wanted: Vec<bool>,
    /// The height of its first node in meters: the level of water, which is flat.
    pub height: f64,
}

impl SurfaceGrid {
    /// The corner at the start of the row `row` and the column `col`.
    #[must_use]
    pub fn corner(&self, row: usize, col: usize) -> [f64; 2] {
        self.corners[row * (self.cols + 1) + col]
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
            let body = item.offset + BODY;
            match item.kind {
                ItemKind::Terrain => {
                    let quads_at = after_vegetation(&r, body + 0xEE)?;
                    let (right, next) = quads(&r, quads_at, materials)?;
                    let (left, _) = quads(&r, next, materials)?;
                    let mut sides = Vec::new();
                    for (found, at, on_right) in [(right, 0x52, true), (left, 0xA0, false)] {
                        if let Some(quads) = found {
                            sides.push(StripSide {
                                right: on_right,
                                size: f64::from(r.u16(body + at)?) / 10.0,
                                profile: r.u64(body + at + 2)?,
                                quads,
                            });
                        }
                    }
                    if !sides.is_empty() {
                        out.push(Surface::Strip {
                            start: r.u64(body)?,
                            end: r.u64(body + 8)?,
                            sides,
                        });
                    }
                }
                ItemKind::BezierPatch => {
                    let quads_at = after_vegetation(&r, body + 0xF1)?;
                    if let (Some(quads), _) = quads(&r, quads_at, materials)? {
                        let mut control = Box::new([[0.0; 2]; 16]);
                        for (k, point) in control.iter_mut().enumerate() {
                            *point = [
                                f64::from(r.f32(body + 12 * k)?),
                                f64::from(r.f32(body + 12 * k + 8)?),
                            ];
                        }
                        out.push(Surface::Patch {
                            node: r.u64(body + 0xC4)?,
                            control,
                            quads,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }
}

/// Past the list of vegetation at `at`.
fn after_vegetation(r: &Reader<'_>, at: usize) -> Result<usize, MapError> {
    Ok(at + 4 + 0x14 * r.count(at, 0, 0x14)?)
}

/// The quad block at `at` if a quad of it has one of the `materials`, and where
/// the block ends.
fn quads(
    r: &Reader<'_>,
    at: usize,
    materials: &HashSet<u64>,
) -> Result<(Option<Quads>, usize), MapError> {
    let end = quad_info(r, at)?;
    let count = usize::from(r.u16(at)?);
    let mut asked = vec![false; count];
    for (k, asked) in asked.iter_mut().enumerate() {
        *asked = materials.contains(&r.u64(at + 2 + 0x0A * k)?);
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
    // The low byte of a quad is the index of its material.
    let wanted = (0..stored)
        .map(|k| {
            let material = usize::from(r.u8(size_at + 8 + 4 * k)?);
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
                [f64::from(r.f32(p + 4)?), f64::from(r.f32(p + 12)?)],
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
    /// `profiles` gives the column widths of a terrain profile. A surface whose node
    /// is not in `nodes`, or with a corner that is not a number, gives nothing.
    #[must_use]
    pub fn grids(
        &self,
        nodes: &HashMap<u64, Node>,
        profiles: &HashMap<u64, Vec<f64>>,
    ) -> Vec<SurfaceGrid> {
        match self {
            Self::Strip { start, end, sides } => {
                let (Some(start), Some(end)) = (nodes.get(start), nodes.get(end)) else {
                    return Vec::new();
                };
                sides
                    .iter()
                    .filter_map(|side| strip(start, end, side, profiles))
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
                        let (down, across) = (bernstein(row), bernstein(col));
                        let mut at = [node.position[0], node.position[2]];
                        for (k, point) in control.iter().enumerate() {
                            let weight = down[k / 4] * across[k % 4];
                            at[0] += weight * point[0];
                            at[1] += weight * point[1];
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
/// from it in the direction the two nodes face, turned a quarter and blended.
fn strip(
    start: &Node,
    end: &Node,
    side: &StripSide,
    profiles: &HashMap<u64, Vec<f64>>,
) -> Option<SurfaceGrid> {
    let quads = &side.quads;
    let widths = profiles.get(&side.profile).map_or(&[][..], Vec::as_slice);
    let reach = columns(widths, quads.cols, side.size);
    let line = road_curve(start, end, quads.rows);
    let (from, to) = (start.forward(), end.forward());
    let sign = if side.right { 1.0 } else { -1.0 };
    grid(quads, start, |along, across| {
        let row = (along * quads.rows as f64).round() as usize;
        let col = (across * quads.cols as f64).round() as usize;
        let facing = [0, 1].map(|k| from[k] * (1.0 - along) + to[k] * along);
        let length = facing[0].hypot(facing[1]).max(1e-9);
        let out = sign * reach[col] / length;
        [
            line[row][0] - facing[1] * out,
            line[row][1] + facing[0] * out,
        ]
    })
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

/// The grid of `quads` with its corners where `at(row, column)` says, both from 0
/// to 1, but for the moved ones.
fn grid(quads: &Quads, first: &Node, at: impl Fn(f64, f64) -> [f64; 2]) -> Option<SurfaceGrid> {
    let (rows, cols) = (quads.rows, quads.cols);
    let mut corners = Vec::with_capacity((rows + 1) * (cols + 1));
    for row in 0..=rows {
        for col in 0..=cols {
            corners.push(at(row as f64 / rows as f64, col as f64 / cols as f64));
        }
    }
    for (row, col, from_node) in &quads.moved {
        // A few surfaces keep the corners of a larger size they once had.
        if *row <= rows && *col <= cols {
            corners[row * (cols + 1) + col] = [
                first.position[0] + from_node[0],
                first.position[2] + from_node[1],
            ];
        }
    }
    corners
        .iter()
        .flatten()
        .all(|v| v.is_finite())
        .then(|| SurfaceGrid {
            cols,
            rows,
            corners,
            wanted: quads.wanted.clone(),
            height: first.position[1],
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

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
    }

    #[test]
    fn a_strip_goes_out_from_the_line_between_its_nodes_by_the_widths_of_its_profile() {
        let nodes = HashMap::from([(1, node(100.0, 200.0)), (2, node(100.0, 100.0))]);
        let profiles = HashMap::from([(9, vec![2.0, 10.0])]);
        let side = |right| StripSide {
            right,
            size: 30.0,
            profile: 9,
            quads: all(4, 2),
        };
        let surface = Surface::Strip {
            start: 1,
            end: 2,
            sides: vec![side(true), side(false)],
        };
        let grids = surface.grids(&nodes, &profiles);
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
        quads.moved = vec![(1, 1, [50.0, -130.0]), (7, 0, [1.0, 1.0])];
        let surface = Surface::Strip {
            start: 1,
            end: 2,
            sides: vec![StripSide {
                right: true,
                size: 30.0,
                profile: 0,
                quads,
            }],
        };
        let grid = &surface.grids(&nodes, &HashMap::new())[0];
        assert!(near(grid.corner(1, 1), [150.0, 70.0]));
        assert!(near(grid.corner(0, 1), [130.0, 200.0]));
    }

    #[test]
    fn a_patch_ends_on_its_corner_control_points() {
        let mut control = [[0.0; 2]; 16];
        for (k, point) in control.iter_mut().enumerate() {
            *point = [(k % 4) as f64 * 10.0, (k / 4) as f64 * 20.0];
        }
        let surface = Surface::Patch {
            node: 1,
            control: Box::new(control),
            quads: all(3, 2),
        };
        let grid = &surface.grids(&HashMap::from([(1, node(5.0, 7.0))]), &HashMap::new())[0];
        assert!(near(grid.corner(0, 0), [5.0, 7.0]));
        assert!(near(grid.corner(0, 3), [35.0, 7.0]));
        assert!(near(grid.corner(2, 0), [5.0, 67.0]));
        assert!(near(grid.corner(1, 3), [35.0, 37.0]));
    }

    #[test]
    fn a_surface_without_its_node_or_with_a_corner_that_is_no_number_is_left_out() {
        let patch = |x: f64| Surface::Patch {
            node: 1,
            control: Box::new([[x, 0.0]; 16]),
            quads: all(1, 1),
        };
        let nodes = HashMap::from([(1, node(0.0, 0.0))]);
        assert!(
            patch(1.0)
                .grids(&HashMap::new(), &HashMap::new())
                .is_empty()
        );
        assert!(patch(f64::NAN).grids(&nodes, &HashMap::new()).is_empty());
        assert_eq!(patch(1.0).grids(&nodes, &HashMap::new()).len(), 1);
    }
}
