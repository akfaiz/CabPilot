//! Candidate searches for road connections and company grounds. Both return candidates
//! in the order of the original scan, including where two roads end at the same spot.

use std::collections::HashMap;

use scs_world::Sectors;

/// Road nodes by x, shared by the terminals and the yards.
pub(super) struct RoadNodes(Vec<(u64, [f64; 2])>);

impl RoadNodes {
    pub(super) fn new(sectors: &Sectors, nodes: impl Iterator<Item = u64>) -> Self {
        let mut nodes: Vec<_> = nodes
            .filter_map(|uid| {
                let [x, _, z] = sectors.nodes.get(&uid)?.position;
                (x.is_finite() && z.is_finite()).then_some((uid, [x, z]))
            })
            .collect();
        nodes.sort_unstable_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        Self(nodes)
    }

    /// The square around a point. The caller checks the exact distance and connectivity.
    pub(super) fn near(&self, [x, z]: [f64; 2], radius: f64) -> Vec<(u64, [f64; 2])> {
        let first = self.0.partition_point(|(_, p)| p[0] - x < -radius);
        let mut found: Vec<_> = self.0[first..]
            .iter()
            .take_while(|(_, p)| p[0] - x <= radius)
            .filter(|(_, p)| (p[1] - z).abs() <= radius)
            .copied()
            .collect();
        found.sort_unstable_by_key(|&(uid, _)| uid);
        found
    }
}

/// Map areas by strips along z. A crossing in Yard::contains needs two corners on
/// opposite sides of the loading point's z, even for a narrow or concave outline.
#[derive(Default)]
pub(super) struct DrawnAreas {
    strips: HashMap<i32, Vec<usize>>,
    large: Vec<usize>,
}

impl DrawnAreas {
    fn strip(z: f32) -> i32 {
        (z / 256.0).floor() as i32
    }

    pub(super) fn new(sectors: &Sectors) -> Self {
        let mut index = Self::default();
        for (id, area) in sectors.map_areas.iter().enumerate() {
            let mut lo = i32::MAX;
            let mut hi = i32::MIN;
            for node in area.nodes.iter().filter_map(|uid| sectors.nodes.get(uid)) {
                let strip = Self::strip(node.position[2] as f32);
                lo = lo.min(strip);
                hi = hi.max(strip);
            }
            // Bound the index even for a shape spanning the whole map.
            if hi.saturating_sub(lo) >= 64 {
                index.large.push(id);
            } else {
                for strip in lo..=hi {
                    index.strips.entry(strip).or_default().push(id);
                }
            }
        }
        index
    }

    pub(super) fn candidates(&self, points: &[[f32; 2]]) -> Vec<usize> {
        if points.is_empty() {
            return Vec::new();
        }
        let mut ids = self.large.clone();
        for &[_, z] in points {
            if let Some(strip) = self.strips.get(&Self::strip(z)) {
                ids.extend_from_slice(strip);
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}
