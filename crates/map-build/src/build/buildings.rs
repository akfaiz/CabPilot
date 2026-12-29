//! The buildings of the map, without those that would cover a road they do not stand at.

use std::collections::HashMap;

use map_tiles::Building;
use rayon::prelude::*;
use scs_world::{Library, Sectors, building_footprint};

use super::levels::Piece;

/// The least height difference (meters) between the foot of a building and a road through
/// its footprint for the road to run under it (a tunnel) or over it (a bridge). Less is a
/// building the road does go through, like a gatehouse or a car wash.
const APART_M: f64 = 4.0;

/// About half the width of a road (meters): a building nearer to its middle covers it.
const ROAD_HALF_M: f64 = 4.0;

/// Side of the cells (meters) in which the buildings at a road are looked for.
const CELL_M: f64 = 64.0;

/// A footprint longer than this (meters) is not looked at: a mod's file can claim any size.
const LONGEST_M: f64 = 1000.0;

/// A footprint with the height its building stands at.
struct Footprint {
    ring: [[f64; 2]; 4],
    foot: f64,
}

/// The footprint of every building model placed on the map. `roads` are the pieces of the
/// drawn roads: a building over a tunnel or under a bridge is left out, for the map has
/// all buildings on the ground and would show it standing on the road.
///
/// The second value counts the buildings left out.
pub(super) fn collect_buildings(
    library: &Library,
    sectors: &Sectors,
    roads: &[Piece],
) -> (Vec<Building>, usize) {
    let (mut buildings, mut footprints) = (Vec::new(), Vec::new());
    for model in &sectors.models {
        let Some((bounds, node)) =
            (library.buildings.get(&model.model)).zip(sectors.nodes.get(&model.node))
        else {
            continue;
        };
        // Under a meter is a fence or a wall, not worth a polygon.
        let Some((ring, height)) =
            building_footprint(bounds, model.scale, node).filter(|(_, height)| *height >= 1.0)
        else {
            continue;
        };
        buildings.push(Building {
            ring: ring.to_vec(),
            height: height.round().min(f64::from(u16::MAX)) as u16,
        });
        footprints.push(Footprint {
            ring,
            foot: node.position[1],
        });
    }
    let covers = covering(&footprints, roads);
    let all = buildings.len();
    let mut covers_road = covers.iter();
    buildings.retain(|_| !covers_road.next().is_some_and(|covers| *covers));
    let left_out = all - buildings.len();
    (buildings, left_out)
}

/// Whether each footprint lies on a road that runs well above or below its foot.
fn covering(footprints: &[Footprint], roads: &[Piece]) -> Vec<bool> {
    let cell = |v: f64| (v / CELL_M).floor() as i32;
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, footprint) in footprints.iter().enumerate() {
        let [x, z] = [0, 1].map(|axis| {
            let along = footprint.ring.map(|corner| corner[axis]);
            // A road piece is found by its middle, which can be a little outside.
            let more = ROAD_HALF_M + super::collect::PIECE_MAX_M;
            (
                along.into_iter().fold(f64::INFINITY, f64::min) - more,
                along.into_iter().fold(f64::NEG_INFINITY, f64::max) + more,
            )
        });
        if x.1 - x.0 > LONGEST_M || z.1 - z.0 > LONGEST_M {
            continue;
        }
        for cx in cell(x.0)..=cell(x.1) {
            for cz in cell(z.0)..=cell(z.1) {
                grid.entry((cx, cz)).or_default().push(i as u32);
            }
        }
    }
    let found: Vec<u32> = roads
        .par_iter()
        .flat_map_iter(|road| {
            let middle = [0, 1].map(|axis| (road.a[axis] + road.b[axis]) / 2.0);
            let near = grid.get(&(cell(middle[0]), cell(middle[1])));
            (near.into_iter().flatten().copied()).filter(move |&i| {
                let footprint = &footprints[i as usize];
                height_inside(road, &footprint.ring)
                    .is_some_and(|height| (height - footprint.foot).abs() >= APART_M)
            })
        })
        .collect();
    let mut covering = vec![false; footprints.len()];
    for i in found {
        covering[i as usize] = true;
    }
    covering
}

/// The height of the road where it runs through the rectangle, or past it nearer than
/// [`ROAD_HALF_M`]: in the middle of that stretch.
fn height_inside(road: &Piece, ring: &[[f64; 2]; 4]) -> Option<f64> {
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for k in 0..4 {
        // How far the ends of the road are inside this side, seen from the side across.
        let (corner, next, across) = (ring[k], ring[(k + 1) % 4], ring[(k + 2) % 4]);
        let inward = [across[0] - next[0], across[1] - next[1]];
        let depth = inward[0].hypot(inward[1]);
        if depth <= 0.0 {
            return None;
        }
        let inside = |p: [f64; 2]| {
            ((p[0] - corner[0]) * inward[0] + (p[1] - corner[1]) * inward[1]) / depth + ROAD_HALF_M
        };
        let (a, b) = (inside(road.a), inside(road.b));
        match (a >= 0.0, b >= 0.0) {
            (true, true) => {}
            (false, true) => from = from.max(a / (a - b)),
            (true, false) => to = to.min(a / (a - b)),
            (false, false) => return None,
        }
    }
    let middle = (from + to) / 2.0;
    let height = road.height_a + (road.height_b - road.height_a) * middle;
    (from <= to && height.is_finite()).then_some(height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road along the x axis that climbs from `from` to `to`, over 100 m in pieces of 10.
    fn road(z: f64, from: f64, to: f64) -> Vec<Piece> {
        let at = |k: u32| from + (to - from) * f64::from(k) / 10.0;
        (0..10)
            .map(|k| Piece {
                a: [f64::from(k) * 10.0, z],
                b: [f64::from(k + 1) * 10.0, z],
                height_a: at(k),
                height_b: at(k + 1),
                item: 0,
            })
            .collect()
    }

    /// A building of 16 by 10 m round this place.
    fn building(x: f64, z: f64, foot: f64) -> Footprint {
        Footprint {
            ring: [
                [x - 8.0, z - 5.0],
                [x + 8.0, z - 5.0],
                [x + 8.0, z + 5.0],
                [x - 8.0, z + 5.0],
            ],
            foot,
        }
    }

    #[test]
    fn a_building_over_a_tunnel_or_under_a_bridge_covers_the_road_and_a_gatehouse_does_not() {
        let buildings = [
            building(50.0, 0.0, 57.0),
            building(50.0, 0.0, 41.0),
            building(50.0, 0.0, 50.0),
        ];
        assert_eq!(
            covering(&buildings, &road(0.0, 49.0, 49.0)),
            [true, true, false]
        );
    }

    #[test]
    fn a_building_beside_the_road_covers_it_only_where_it_reaches_over_its_edge() {
        // Their near sides are 3 m and 5 m from the middle of the road.
        let buildings = [building(50.0, 8.0, 57.0), building(50.0, 10.0, 57.0)];
        assert_eq!(covering(&buildings, &road(0.0, 49.0, 49.0)), [true, false]);
        // Past the end of the road there is none to cover.
        let past = [building(120.0, 0.0, 57.0)];
        assert_eq!(covering(&past, &road(0.0, 49.0, 49.0)), [false]);
    }

    #[test]
    fn the_road_counts_with_its_height_at_the_building() {
        // It climbs from 50 to 60 m, and both buildings stand at 51 m.
        let buildings = [building(10.0, 0.0, 51.0), building(90.0, 0.0, 51.0)];
        assert_eq!(covering(&buildings, &road(0.0, 50.0, 60.0)), [false, true]);
    }

    #[test]
    fn a_turned_building_is_measured_by_its_own_sides() {
        // A square on its corner, 10 m from the middle to each: the box round it
        // reaches the road, the building does not.
        let turned = |x: f64, z: f64| Footprint {
            ring: [[x, z - 10.0], [x + 10.0, z], [x, z + 10.0], [x - 10.0, z]],
            foot: 57.0,
        };
        let buildings = [turned(110.0, 8.0), turned(50.0, 8.0)];
        assert_eq!(covering(&buildings, &road(0.0, 49.0, 49.0)), [false, true]);
    }

    #[test]
    fn a_footprint_of_any_size_or_of_none_is_passed_over() {
        let mut huge = building(0.0, 0.0, 57.0);
        huge.ring = huge.ring.map(|corner| corner.map(|v| v * 1e12));
        let mut flat = building(50.0, 0.0, 57.0);
        flat.ring = [[50.0, 0.0]; 4];
        let mut unknown = road(0.0, 49.0, 49.0);
        for piece in &mut unknown {
            piece.height_a = f64::NAN;
        }
        assert_eq!(
            covering(&[huge, flat], &road(0.0, 49.0, 49.0)),
            [false, false]
        );
        assert_eq!(covering(&[building(50.0, 0.0, 57.0)], &unknown), [false]);
    }
}
