//! Landmasses the game draws at another scale than the rest.
//!
//! The picture under the game's map has one scale, about 1:19, but the game draws
//! Britain's roads at about 1:15. One placement for the whole picture therefore
//! cannot fit both: where the mainland sits on its land, Britain's roads spread out
//! of theirs. A road network that is cut off from the mainland's (Britain, an island)
//! gets a placement of its own, found from its roads, and carries with it the land
//! round it that has no roads (Ireland, the Hebrides).

use std::collections::HashMap;

use super::Window;
use crate::land::distance_squared;
use crate::vtiler::Line;

/// A road network of fewer road lines than this is a fragment, not a landmass.
const MIN_LINES: usize = 400;
/// Road points kept of a network, spread over it.
const KEEP_POINTS: usize = 4000;
/// Road points a placement is tried on.
const TRY_POINTS: usize = 1500;
/// A network of fewer kept points than this is too small to fit a placement on.
const MIN_POINTS: usize = 200;
/// Road points of the mainland's network (the sample of it that a network
/// keeps is thin: about one in several hundred roads) on a piece of land that
/// make it a part of the mainland: islands the mainland's roads reach by bridge
/// (Funen, Zealand) are not landmasses of their own and never move.
const MAINLAND_POINTS: usize = 8;
/// A network already this much on land is left where it is.
const FINE_SHARE: f64 = 0.97;
/// A placement must put this much more of the roads on land, and this much in all.
const MIN_GAIN: f64 = 0.05;
const MIN_SHARE: f64 = 0.9;
/// Pictures of more pixels than this are left alone (the work is held in memory).
const MAX_PIXELS: usize = 120_000_000;
/// The farthest a road point counts as off the land, in meters; what a placement pays
/// for each unit of the logarithm of its scale, in meters; and what it pays for each
/// meter it moves in the first search: of the coasts that would hold the roads, the
/// nearest is the right one.
const FAR_M: f64 = 20_000.0;
const SCALE_COST_M: f64 = 300.0;
const MOVE_COST: f64 = 0.02;
/// How far a placement may differ from the picture's.
const SCALE_RANGE: (f64, f64) = (0.95, 1.45);
const TURN_LIMIT: f64 = 3.0 * std::f64::consts::PI / 180.0;
const MOVE_LIMIT_M: f64 = 15_000.0;
const MOVE_STEP_M: f64 = 1500.0;

/// The road networks of the map: roads that run into each other, largest first.
/// Each is some of its road points. Ferries and trains do not join networks, so
/// Britain is one by itself.
#[must_use]
pub fn road_networks(lines: &[Line]) -> Vec<Vec<[f64; 2]>> {
    fn find(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            let up = parent[parent[i as usize] as usize];
            parent[i as usize] = up;
            i = up;
        }
        i
    }
    // Roads meet at a node, to the meter.
    let key = |p: [f64; 2]| {
        (u64::from(p[0].round() as i32 as u32) << 32) | u64::from(p[1].round() as i32 as u32)
    };
    let mut parent: Vec<u32> = (0..lines.len() as u32).collect();
    let mut ends: Vec<(u64, u32)> = Vec::with_capacity(2 * lines.len());
    for (k, line) in lines.iter().enumerate() {
        if line.a.iter().chain(&line.b).all(|v| v.is_finite()) {
            ends.push((key(line.a), k as u32));
            ends.push((key(line.b), k as u32));
        }
    }
    ends.sort_unstable();
    for pair in ends.windows(2) {
        if pair[0].0 == pair[1].0 {
            let (a, b) = (find(&mut parent, pair[0].1), find(&mut parent, pair[1].1));
            if a != b {
                parent[b as usize] = a;
            }
        }
    }
    let mut size: HashMap<u32, usize> = HashMap::new();
    for k in 0..lines.len() as u32 {
        *size.entry(find(&mut parent, k)).or_default() += 1;
    }
    let mut roots: Vec<(u32, usize)> = size.into_iter().filter(|(_, n)| *n >= MIN_LINES).collect();
    roots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let index: HashMap<u32, usize> = roots.iter().enumerate().map(|(i, r)| (r.0, i)).collect();
    let mut out: Vec<Vec<[f64; 2]>> = vec![Vec::new(); roots.len()];
    let mut seen = vec![0_usize; roots.len()];
    for (k, line) in lines.iter().enumerate() {
        let Some(&i) = index.get(&find(&mut parent, k as u32)) else {
            continue;
        };
        let stride = (roots[i].1 / KEEP_POINTS).max(1);
        if seen[i].is_multiple_of(stride) && line.a.iter().all(|v| v.is_finite()) {
            out[i].push(line.a);
        }
        seen[i] += 1;
    }
    out
}

/// How a landmass of the picture was moved to sit on its own roads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmass {
    /// Road points of its network that the fit used.
    pub road_points: usize,
    /// Pixels of land that moved with it.
    pub land_pixels: usize,
    /// The middle of its roads, in game meters: the point it was scaled about.
    pub centre: [f64; 2],
    /// How much larger it was drawn (1.27 is a scale of 1:15 on a picture of 1:19).
    pub scale: f64,
    /// How far it was turned, in degrees.
    pub turn_deg: f64,
    /// How far it was moved, after the scaling about the middle of its roads, in
    /// game meters.
    pub moved_m: [f64; 2],
    /// The share of the network's road points on land before and after.
    pub on_land_before: f64,
    pub on_land_after: f64,
}

/// A similarity of the plane about a centre: a game position of the picture is
/// scaled and turned about it, then moved by `by`.
#[derive(Clone, Copy, Debug)]
struct Pose {
    scale: f64,
    turn: f64,
    by: [f64; 2],
}

impl Pose {
    /// Where the picture's position `q` lies after the move.
    fn forward(self, centre: [f64; 2], q: [f64; 2]) -> [f64; 2] {
        let (sin, cos) = self.turn.sin_cos();
        let (dx, dz) = (
            (q[0] - centre[0]) * self.scale,
            (q[1] - centre[1]) * self.scale,
        );
        [
            centre[0] + dx * cos - dz * sin + self.by[0],
            centre[1] + dx * sin + dz * cos + self.by[1],
        ]
    }

    /// The picture's position that lies at `g` after the move.
    fn inverse(self, centre: [f64; 2], g: [f64; 2]) -> [f64; 2] {
        let (sin, cos) = self.turn.sin_cos();
        let (dx, dz) = (g[0] - centre[0] - self.by[0], g[1] - centre[1] - self.by[1]);
        [
            centre[0] + (dx * cos + dz * sin) / self.scale,
            centre[1] + (-dx * sin + dz * cos) / self.scale,
        ]
    }
}

/// One component of land of the window: its pixels, and where they are.
struct Piece {
    pixels: usize,
    sum: [f64; 2],
    low: [usize; 2],
    high: [usize; 2],
}

/// A landmass that has a placement of its own.
struct Moved {
    network: usize,
    centre: [f64; 2],
    pose: Pose,
    report: Landmass,
}

impl Window {
    /// Game position of the point `(px, pz)` (as fractions) of the window.
    fn position_of(&self, px: f64, pz: f64) -> [f64; 2] {
        [
            self.center[0]
                + self.shift[0]
                + (px + self.first[0] as f64 - self.pixels[0] / 2.0) * self.per_pixel[0],
            self.center[1]
                + self.shift[1]
                + (pz + self.first[1] as f64 - self.pixels[1] / 2.0) * self.per_pixel[1],
        ]
    }

    /// The share of `points` that lie on land.
    #[must_use]
    pub fn on_land(&self, points: &[[f64; 2]]) -> f64 {
        if points.is_empty() {
            return 0.0;
        }
        let on = points.iter().filter(|p| self.land_at(p[0], p[1])).count();
        on as f64 / points.len() as f64
    }

    /// Labels the land of the window by the piece it is part of (0 is sea).
    fn pieces(&self) -> (Vec<u32>, Vec<Piece>) {
        let (w, h) = (self.size[0], self.size[1]);
        let mut label = vec![0_u32; w * h];
        let mut pieces: Vec<Piece> = Vec::new();
        let mut stack = Vec::new();
        for start in 0..w * h {
            if !self.land[start] || label[start] != 0 {
                continue;
            }
            let id = pieces.len() as u32 + 1;
            let mut piece = Piece {
                pixels: 0,
                sum: [0.0; 2],
                low: [usize::MAX; 2],
                high: [0; 2],
            };
            label[start] = id;
            stack.push(start);
            while let Some(k) = stack.pop() {
                let (i, j) = (k % w, k / w);
                piece.pixels += 1;
                piece.sum[0] += i as f64;
                piece.sum[1] += j as f64;
                piece.low = [piece.low[0].min(i), piece.low[1].min(j)];
                piece.high = [piece.high[0].max(i), piece.high[1].max(j)];
                let mut visit = |n: usize| {
                    if self.land[n] && label[n] == 0 {
                        label[n] = id;
                        stack.push(n);
                    }
                };
                if i > 0 {
                    visit(k - 1);
                }
                if i + 1 < w {
                    visit(k + 1);
                }
                if j > 0 {
                    visit(k - w);
                }
                if j + 1 < h {
                    visit(k + w);
                }
            }
            pieces.push(piece);
        }
        (label, pieces)
    }

    fn label_at(&self, label: &[u32], q: [f64; 2]) -> u32 {
        let (px, pz) = self.pixel_of(q[0], q[1]);
        let (i, j) = (px.floor() as i64, pz.floor() as i64);
        if i < 0 || j < 0 || i >= self.size[0] as i64 || j >= self.size[1] as i64 {
            return 0;
        }
        label[j as usize * self.size[0] + i as usize]
    }

    /// Gives each road network that is cut off from the biggest one, and sits badly
    /// on the picture, a placement of its own: the land it is on (and the land near
    /// it that has no roads) is scaled, turned and moved to where its roads lie on
    /// it. `networks` is [`road_networks`]: the first is the mainland's, whose
    /// placement [`Window::align`] has given.
    pub fn fit_landmasses(&mut self, networks: &[Vec<[f64; 2]>]) -> Vec<Landmass> {
        if networks.len() < 2 || self.size[0] * self.size[1] > MAX_PIXELS {
            return Vec::new();
        }
        let before: Vec<f64> = networks.iter().map(|n| self.on_land(n)).collect();
        let wanted: Vec<bool> = networks
            .iter()
            .enumerate()
            .map(|(k, n)| k > 0 && n.len() >= MIN_POINTS && before[k] < FINE_SHARE)
            .collect();
        if !wanted.contains(&true) {
            return Vec::new();
        }
        let (label, pieces) = self.pieces();

        // Land that the picture's edge cuts off goes on past it, and stays with that.
        let cut_off =
            |piece: &Piece| (0..2).any(|k| piece.low[k] == 0 || piece.high[k] + 1 == self.size[k]);

        // The piece each network is mostly on is its own, and stays with it; but a
        // piece that the mainland's roads reach is the mainland's. Of the rest, a
        // piece goes with the network that has the road point nearest to its middle.
        let mut home = vec![usize::MAX; pieces.len()];
        // The road points of the mainland's network on each piece.
        let mut mainland = vec![0_usize; pieces.len()];
        let mut top_piece = vec![0_u32; networks.len()];
        for (k, points) in networks.iter().enumerate() {
            let mut votes: HashMap<u32, usize> = HashMap::new();
            for p in points {
                let id = self.label_at(&label, *p);
                if id != 0 {
                    *votes.entry(id).or_default() += 1;
                }
            }
            if k == 0 {
                for (id, n) in &votes {
                    mainland[*id as usize - 1] = *n;
                }
            }
            let top = votes
                .iter()
                .max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id)));
            if let Some((&id, _)) = top {
                top_piece[k] = id;
                if home[id as usize - 1] == usize::MAX {
                    home[id as usize - 1] = k;
                }
            }
        }
        // A network on a piece that another network is the home of is a part of
        // that landmass whose roads do not run into the rest of it, not a landmass.
        let wanted: Vec<bool> = wanted
            .iter()
            .enumerate()
            .map(|(k, w)| {
                *w && top_piece[k] != 0
                    && home[top_piece[k] as usize - 1] == k
                    && mainland[top_piece[k] as usize - 1] < MAINLAND_POINTS
                    && !cut_off(&pieces[top_piece[k] as usize - 1])
            })
            .collect();
        if !wanted.contains(&true) {
            return Vec::new();
        }
        let nearest: Vec<(usize, [f64; 2])> = networks
            .iter()
            .enumerate()
            .flat_map(|(k, n)| {
                let step = (n.len() / 600).max(1);
                n.iter().step_by(step).map(move |p| (k, *p))
            })
            .collect();
        let owner: Vec<usize> = pieces
            .iter()
            .enumerate()
            .map(|(idx, piece)| {
                if mainland[idx] >= MAINLAND_POINTS || cut_off(piece) {
                    return 0;
                }
                if home[idx] != usize::MAX {
                    return home[idx];
                }
                let middle = self.position_of(
                    piece.sum[0] / piece.pixels as f64 + 0.5,
                    piece.sum[1] / piece.pixels as f64 + 0.5,
                );
                nearest
                    .iter()
                    .min_by(|a, b| {
                        let da = (a.1[0] - middle[0]).hypot(a.1[1] - middle[1]);
                        let db = (b.1[0] - middle[0]).hypot(b.1[1] - middle[1]);
                        da.total_cmp(&db)
                    })
                    .map_or(0, |n| n.0)
            })
            .collect();

        let mut moved: Vec<Moved> = Vec::new();
        for (k, network) in networks.iter().enumerate().skip(1) {
            if !wanted[k] {
                continue;
            }
            let members: Vec<usize> = (0..pieces.len()).filter(|i| owner[*i] == k).collect();
            if members.is_empty() {
                continue;
            }
            if let Some((centre, pose, report)) =
                self.fit_one(network, &label, &pieces, &members, before[k])
            {
                moved.push(Moved {
                    network: k,
                    centre,
                    pose,
                    report,
                });
            }
        }
        if moved.is_empty() {
            return Vec::new();
        }

        // Draw the moved landmasses again, each where its placement puts it.
        let (w, h) = (self.size[0], self.size[1]);
        let group_of = |id: u32| -> Option<usize> {
            if id == 0 {
                return None;
            }
            let network = owner[id as usize - 1];
            moved.iter().position(|m| m.network == network)
        };
        let mut land = self.land.clone();
        for (k, id) in label.iter().enumerate() {
            if group_of(*id).is_some() {
                land[k] = false;
            }
        }
        for (n, m) in moved.iter().enumerate() {
            let (mut low, mut high) = ([usize::MAX; 2], [0_usize; 2]);
            for (i, piece) in pieces.iter().enumerate() {
                if owner[i] != m.network {
                    continue;
                }
                for a in 0..2 {
                    low[a] = low[a].min(piece.low[a]);
                    high[a] = high[a].max(piece.high[a]);
                }
            }
            // The box of the pieces after the move, in pixels of the window.
            let corners = [
                (low[0] as f64, low[1] as f64),
                ((high[0] + 1) as f64, low[1] as f64),
                (low[0] as f64, (high[1] + 1) as f64),
                ((high[0] + 1) as f64, (high[1] + 1) as f64),
            ];
            let (mut x0, mut z0, mut x1, mut z1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for (cx, cz) in corners {
                let g = m.pose.forward(m.centre, self.position_of(cx, cz));
                let (px, pz) = self.pixel_of(g[0], g[1]);
                x0 = x0.min(px);
                z0 = z0.min(pz);
                x1 = x1.max(px);
                z1 = z1.max(pz);
            }
            let (i0, i1) = (
                x0.floor().max(0.0) as usize,
                (x1.ceil().max(0.0) as usize).min(w),
            );
            let (j0, j1) = (
                z0.floor().max(0.0) as usize,
                (z1.ceil().max(0.0) as usize).min(h),
            );
            for j in j0..j1 {
                for i in i0..i1 {
                    let mut hits = 0;
                    for (ox, oz) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let g = self.position_of(i as f64 + ox, j as f64 + oz);
                        let q = m.pose.inverse(m.centre, g);
                        if group_of(self.label_at(&label, q)) == Some(n) {
                            hits += 1;
                        }
                    }
                    if hits >= 2 {
                        land[j * w + i] = true;
                    }
                }
            }
        }
        self.land = land;
        moved.into_iter().map(|m| m.report).collect()
    }

    /// The placement of one network's landmass, if one is found that puts the roads
    /// on land much better than the picture's own does: the centre it turns about,
    /// the placement and what it did.
    fn fit_one(
        &self,
        network: &[[f64; 2]],
        label: &[u32],
        pieces: &[Piece],
        members: &[usize],
        share_before: f64,
    ) -> Option<([f64; 2], Pose, Landmass)> {
        // The land of the landmass, in a box with room round it.
        let room = (FAR_M / self.per_pixel[0].min(self.per_pixel[1])).ceil() as usize;
        let (mut low, mut high) = ([usize::MAX; 2], [0_usize; 2]);
        let mut land_pixels = 0;
        for i in members {
            for a in 0..2 {
                low[a] = low[a].min(pieces[*i].low[a]);
                high[a] = high[a].max(pieces[*i].high[a]);
            }
            land_pixels += pieces[*i].pixels;
        }
        let low = [low[0].saturating_sub(room), low[1].saturating_sub(room)];
        let high = [
            (high[0] + room).min(self.size[0] - 1),
            (high[1] + room).min(self.size[1] - 1),
        ];
        let (bw, bh) = (high[0] - low[0] + 1, high[1] - low[1] + 1);
        let mut mask = vec![false; bw * bh];
        for j in 0..bh {
            for i in 0..bw {
                let id = label[(low[1] + j) * self.size[0] + low[0] + i];
                mask[j * bw + i] = id != 0 && members.contains(&(id as usize - 1));
            }
        }
        let distance = distance_squared(&mask, bw, bh);
        let per = (self.per_pixel[0] * self.per_pixel[1]).sqrt();

        let step = (network.len() / TRY_POINTS).max(1);
        let sample: Vec<[f64; 2]> = network.iter().step_by(step).copied().collect();
        let centre = [
            sample.iter().map(|p| p[0]).sum::<f64>() / sample.len() as f64,
            sample.iter().map(|p| p[1]).sum::<f64>() / sample.len() as f64,
        ];
        // The cost of a placement (meters from the land, a road point by road point,
        // and a price for the scale), and the share of the road points inside.
        let measure = |pose: Pose| -> (f64, f64) {
            let (mut sum, mut inside) = (0.0, 0_usize);
            for p in &sample {
                let q = pose.inverse(centre, *p);
                let (px, pz) = self.pixel_of(q[0], q[1]);
                let (i, j) = (
                    px.floor() as i64 - low[0] as i64,
                    pz.floor() as i64 - low[1] as i64,
                );
                let d2 = if i < 0 || j < 0 || i >= bw as i64 || j >= bh as i64 {
                    f64::MAX
                } else {
                    distance[j as usize * bw + i as usize]
                };
                if d2 == 0.0 {
                    inside += 1;
                }
                sum += (d2.sqrt() * per).min(FAR_M);
            }
            let n = sample.len() as f64;
            (
                sum / n + SCALE_COST_M * pose.scale.ln().abs(),
                inside as f64 / n,
            )
        };
        let cost = |pose: Pose| measure(pose).0;

        // A coarse search of the scale and the move: the best placement when a move has
        // its price, and the best when it has none.
        let still = Pose {
            scale: 1.0,
            turn: 0.0,
            by: [0.0, 0.0],
        };
        let mut near = (still, cost(still));
        let mut any = near;
        let moves = (MOVE_LIMIT_M / MOVE_STEP_M) as i64;
        let scales = ((SCALE_RANGE.1 - SCALE_RANGE.0) / 0.02).round() as i64;
        for s in 0..=scales {
            for x in -moves..=moves {
                for z in -moves..=moves {
                    let pose = Pose {
                        scale: SCALE_RANGE.0 + s as f64 * 0.02,
                        turn: 0.0,
                        by: [x as f64 * MOVE_STEP_M, z as f64 * MOVE_STEP_M],
                    };
                    let free = cost(pose);
                    let priced = free + MOVE_COST * pose.by[0].hypot(pose.by[1]);
                    if priced < near.1 {
                        near = (pose, priced);
                    }
                    if free < any.1 {
                        any = (pose, free);
                    }
                }
            }
        }
        // The nearest one, if it holds the roads; a landmass at another scale (Britain)
        // may have to move farther than its price allows.
        let (best, after) = [near.0, any.0].into_iter().find_map(|start| {
            let pose = finer(start, &cost);
            let after = measure(pose).1;
            (after >= share_before + MIN_GAIN && after >= MIN_SHARE).then_some((pose, after))
        })?;
        Some((
            centre,
            best,
            Landmass {
                road_points: network.len(),
                land_pixels,
                centre,
                scale: best.scale,
                turn_deg: best.turn.to_degrees(),
                moved_m: best.by,
                on_land_before: share_before,
                on_land_after: after,
            },
        ))
    }
}

/// The placement of the least `cost` that small steps of the scale, the turn and the
/// move lead to from `best`.
fn finer(mut best: Pose, cost: &impl Fn(Pose) -> f64) -> Pose {
    let mut best_cost = cost(best);
    let mut steps = (0.02, 1.0_f64.to_radians(), MOVE_STEP_M);
    for _ in 0..7 {
        loop {
            let mut improved = false;
            for axis in 0..4 {
                for sign in [-1.0, 1.0] {
                    let mut pose = best;
                    match axis {
                        0 => pose.scale += sign * steps.0,
                        1 => pose.turn += sign * steps.1,
                        2 => pose.by[0] += sign * steps.2,
                        _ => pose.by[1] += sign * steps.2,
                    }
                    if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&pose.scale)
                        || pose.turn.abs() > TURN_LIMIT
                        || pose.by.iter().any(|v| v.abs() > MOVE_LIMIT_M)
                    {
                        continue;
                    }
                    let c = cost(pose);
                    if c < best_cost - 1e-9 {
                        (best, best_cost) = (pose, c);
                        improved = true;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        steps = (steps.0 / 2.0, steps.1 / 2.0, steps.2 / 2.0);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Backdrop, Placement, RoadClass};

    fn road(a: [f64; 2], b: [f64; 2]) -> Line {
        Line {
            a,
            b,
            class: RoadClass::Local,
            secret: false,
            level: 0,
        }
    }

    /// A grid of short roads over the box `lo..hi`, every `gap` meters.
    fn grid(lo: [f64; 2], hi: [f64; 2], gap: f64) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut x = lo[0];
        while x < hi[0] {
            let mut z = lo[1];
            while z < hi[1] {
                lines.push(road([x, z], [x + gap, z]));
                lines.push(road([x, z], [x, z + gap]));
                z += gap;
            }
            x += gap;
        }
        lines
    }

    #[test]
    fn roads_that_meet_are_one_network_and_far_ones_are_not() {
        let mut lines = grid([0.0, 0.0], [20_000.0, 20_000.0], 500.0);
        lines.extend(grid([50_000.0, 0.0], [60_000.0, 10_000.0], 500.0));
        lines.push(road([1.0e6, 0.0], [1.0e6 + 100.0, 0.0]));
        let networks = road_networks(&lines);
        assert_eq!(networks.len(), 2, "the single road is a fragment");
        assert!(networks[0].len() > networks[1].len());
        assert!(networks[0].iter().all(|p| p[0] < 30_000.0));
    }

    /// A picture of 600 x 600 pixels of 100 m with a mainland in the east and two
    /// islands in the west, as the picture has them (1:19).
    fn picture() -> Backdrop {
        let mut rgba = Vec::new();
        for z in 0..600 {
            for x in 0..600 {
                let mainland = x >= 360;
                let island = (60..160).contains(&x) && (200..400).contains(&z);
                let second = (60..160).contains(&x) && (440..520).contains(&z);
                rgba.extend(if mainland || island || second {
                    [51, 51, 51, 255]
                } else {
                    [156, 156, 155, 255]
                });
            }
        }
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [60_000.0, 60_000.0],
        };
        Backdrop::from_rgba(600, 600, rgba, placement).unwrap()
    }

    #[test]
    fn an_island_drawn_larger_than_the_picture_gets_a_placement_of_its_own() {
        // The picture's island spans x -24..-14 km, z -10..10 km (pixels 60..160,
        // 200..400). The game draws it 1.27 times larger about its middle, which is
        // at (-19 km, 0), the mainland as it is.
        let backdrop = picture();
        let mut window = backdrop
            .window([-40_000.0, -30_000.0], [30_000.0, 30_000.0], 1.0e7)
            .unwrap();
        let scale = 1.27;
        let mut lines = grid([8_000.0, -25_000.0], [28_000.0, 25_000.0], 500.0);
        lines.extend(grid(
            [-19_000.0 - 5_000.0 * scale, -10_000.0 * scale],
            [-19_000.0 + 5_000.0 * scale, 10_000.0 * scale],
            500.0,
        ));
        let networks = road_networks(&lines);
        assert_eq!(networks.len(), 2);
        let island: Vec<[f64; 2]> = networks[1].clone();
        let before = window.on_land(&island);
        assert!(before < 0.9, "the island's roads stick out: {before}");
        let fitted = window.fit_landmasses(&networks);
        assert_eq!(fitted.len(), 1, "{fitted:?}");
        let f = fitted[0];
        assert!((f.scale - scale).abs() < 0.06, "{f:?}");
        assert!(f.on_land_after > 0.92, "{f:?}");
        assert!(window.on_land(&island) > 0.92);
        // The mainland did not move.
        assert!(window.land_at(15_000.0, 0.0));
        assert!(!window.land_at(5_000.0, 0.0));
        // The second island has no roads and came along: it was at z 14 to 22 km
        // and is now about 1.27 times further from the middle.
        assert!(
            window.land_at(-19_000.0, 25_000.0),
            "moved out with the first"
        );
        assert!(!window.land_at(-19_000.0, 40_000.0));
    }
    #[test]
    fn an_island_with_roads_of_the_mainland_does_not_go_with_a_small_network() {
        // As the test above, but the second island (x -24 to -14 km, z 14 to 22 km,
        // middle at (-19 km, 18 km)) has roads of the mainland's network in its
        // far corner, linked to the mainland by a road along z = 21.5 km. The first
        // island's network is nearer to the middle of the second island than any
        // of those roads, but the second island is not its own: it must not go
        // along when the first one is moved.
        let backdrop = picture();
        let mut window = backdrop
            .window([-40_000.0, -30_000.0], [30_000.0, 30_000.0], 1.0e7)
            .unwrap();
        let scale = 1.4;
        let mut lines = grid([8_000.0, -25_000.0], [28_000.0, 25_000.0], 500.0);
        lines.extend(grid(
            [-19_000.0 - 5_000.0 * scale, -10_000.0 * scale],
            [-19_000.0 + 5_000.0 * scale, 10_000.0 * scale],
            500.0,
        ));
        lines.extend(grid([-15_000.0, 21_000.0], [-14_000.0, 22_000.0], 100.0));
        let mut x = -14_000.0;
        while x < 8_000.0 {
            lines.push(road([x, 21_500.0], [x + 500.0, 21_500.0]));
            x += 500.0;
        }
        let networks = road_networks(&lines);
        assert_eq!(networks.len(), 2, "the corner's roads join the mainland's");
        let fitted = window.fit_landmasses(&networks);
        assert_eq!(fitted.len(), 1, "{fitted:?}");
        // The second island stays where the picture has it.
        assert!(window.land_at(-19_000.0, 18_000.0), "stayed");
        assert!(!window.land_at(-19_000.0, 27_000.0), "did not move out");
    }

    /// A picture of 600 x 600 pixels of 100 m with the mainland in the east and the
    /// `land` given, by the pixel.
    fn picture_with(land: impl Fn(i32, i32) -> bool) -> Backdrop {
        let mut rgba = Vec::new();
        for z in 0..600 {
            for x in 0..600 {
                rgba.extend(if x >= 360 || land(x, z) {
                    [51, 51, 51, 255]
                } else {
                    [156, 156, 155, 255]
                });
            }
        }
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [60_000.0, 60_000.0],
        };
        Backdrop::from_rgba(600, 600, rgba, placement).unwrap()
    }

    /// The mainland's roads and those of an island town of 3 by 4 km round (x, z).
    fn mainland_and_town(x: f64, z: f64) -> Vec<Vec<[f64; 2]>> {
        let mut lines = grid([8_000.0, -25_000.0], [28_000.0, 25_000.0], 500.0);
        lines.extend(grid(
            [x - 1500.0, z - 2000.0],
            [x + 1500.0, z + 2000.0],
            200.0,
        ));
        let networks = road_networks(&lines);
        assert_eq!(networks.len(), 2);
        networks
    }

    #[test]
    fn a_landmass_moves_to_the_nearest_of_the_places_that_hold_its_roads() {
        // The island is 10 by 12 km round (-19 km, 0); the town is half off its east
        // coast. A move of 2 km is enough, and one of 8 km holds the roads as well.
        let backdrop = picture_with(|x, z| (60..160).contains(&x) && (240..360).contains(&z));
        let mut window = backdrop
            .window([-40_000.0, -30_000.0], [30_000.0, 30_000.0], 1.0e7)
            .unwrap();
        let networks = mainland_and_town(-14_000.0, 0.0);
        let fitted = window.fit_landmasses(&networks);
        assert_eq!(fitted.len(), 1, "{fitted:?}");
        let moved = fitted[0].moved_m[0].hypot(fitted[0].moved_m[1]);
        assert!(moved < 3000.0, "{:?}", fitted[0]);
        assert!(window.on_land(&networks[1]) > 0.9);
    }

    #[test]
    fn land_that_the_edge_of_the_picture_cuts_off_stays() {
        let backdrop = picture_with(|x, z| x < 160 && (240..360).contains(&z));
        let mut window = backdrop
            .window([-40_000.0, -30_000.0], [30_000.0, 30_000.0], 1.0e7)
            .unwrap();
        let networks = mainland_and_town(-14_000.0, 0.0);
        assert!(window.on_land(&networks[1]) < 0.9);
        assert!(window.fit_landmasses(&networks).is_empty());
        assert!(window.land_at(-14_200.0, 0.0) && !window.land_at(-13_500.0, 0.0));
    }
}
