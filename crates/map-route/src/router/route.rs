//! What a route is, and how the edges of one become the line to draw and what to say on it.

use std::ops::Range;

use super::{Router, Snap, dist};
use crate::forks::Line;
use crate::graph::{Crossing, Edge, EdgeKind, LineKind, RouteGraph, polyline_length};
use crate::jogs::{Step, straighten};
use crate::lanes::LaneHint;
use crate::straight::{Others, only_passes};
use crate::turns::{bend_over, turns_at, with_turns};

/// A truck no farther into a junction than this has not chosen its way through.
pub(super) const MOUTH_M: f32 = 5.0;
/// A turn onto or off a ring is at most this long.
const RING_TURN_MAX_M: f32 = 60.0;
/// Ways off a ring closer than this are one exit.
const SAME_EXIT_M: f32 = 5.0;
/// A road that bends this much is told of even where it is the only way.
pub(crate) const CORNER_DEG: f32 = 60.0;

/// Junctions this close are one crossing, as long as it reaches no farther than
/// [`CROSSING_REACH_M`]: a road with two carriageways is two of them.
pub(crate) const CROSSING_GAP_M: f32 = 30.0;
pub(crate) const CROSSING_REACH_M: f32 = 60.0;

/// A split and a crossing this close are one choice.
const SAME_CHOICE_M: f32 = 100.0;

/// Traffic lights this close on the way are one stop: a big crossing has more than one signal.
const SAME_LIGHT_M: f32 = 30.0;

/// A route: the points to draw, and its estimated length and time.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<[f32; 2]>,
    pub length_m: f32,
    pub time_s: f32,
    /// Where the route leaves plain road: its crossings, roundabouts, lines and
    /// turns round, in order along the route. The junctions of one crossing are one.
    pub stretches: Vec<Stretch>,
    /// Where it takes one side of a split or goes straight on over a crossing, in
    /// order along the route.
    pub forks: Vec<Fork>,
    /// Where it comes to a traffic light, in meters along the route, in order.
    pub lights_m: Vec<f32>,
    /// The lanes to use at the junctions where not every one leads on, in order along the route.
    pub lanes: Vec<LaneHint>,
}

impl Route {
    /// The ferry and train lines on it, by the game's figures, all together:
    /// zeros when there is none, `None` when one's are not known.
    pub fn crossing(&self) -> Option<Crossing> {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .try_fold(Crossing::default(), |sum, s| s.crossing.map(|c| sum.and(c)))
    }

    /// How much of `length_m` is on ferry and train lines, in meters on the map.
    pub fn ferry_m(&self) -> f32 {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .fold(0.0, |sum, s| sum + s.to_m - s.from_m)
    }

    /// How much of that is on trains; `None` when it is not known of a line which of the two it is.
    pub fn train_m(&self) -> Option<f32> {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .try_fold(0.0, |sum, s| {
                Some(sum + on_train(s.line?, s.to_m - s.from_m))
            })
    }
}

/// What `length_m` on a line of `kind` adds to the way by train.
pub(crate) fn on_train(kind: LineKind, length_m: f32) -> f32 {
    match kind {
        LineKind::Ferry => 0.0,
        LineKind::Train => length_m,
    }
}

/// The way a route takes where the road parts or crosses another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    /// Straight on over a crossing.
    Straight,
}

/// A place where the driver has to choose a way and no turn says which.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fork {
    /// Meters along the route to where the road parts, or to the crossing (its
    /// traffic light, where it has one).
    pub at_m: f32,
    pub side: Side,
    /// The route leaves a large road there, which goes on without it.
    pub exit: bool,
}

/// A stretch of a route that is not plain road, by meters along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub kind: EdgeKind,
    /// For a roundabout, the exit it takes; 0 when not known.
    pub exit: u8,
    /// Where it begins; of a junction as large as an interchange that the route turns
    /// in, where it begins to turn.
    pub from_m: f32,
    pub to_m: f32,
    /// How far the road bends over it, from 30 m before to 30 m after, in degrees,
    /// positive to the right: of a crossing only where the route turns there, of a
    /// roundabout always. Of an interchange left by a loop, over the start of the loop.
    pub bend_deg: Option<f32>,
    /// For a roundabout, where the route turns off it, in meters along the route;
    /// `None` when not known.
    pub off_m: Option<f32>,
    /// For a ferry or train line, the game's figures of it; `None` when not known.
    pub crossing: Option<Crossing>,
    /// For a line, which of the two it is; `None` when not known.
    pub line: Option<LineKind>,
}

/// A stretch by the points of the line it is on.
struct Mark {
    kind: EdgeKind,
    exit: u8,
    first: usize,
    last: usize,
    /// Of a roundabout of several items, the point where the route leaves the ring.
    off: Option<usize>,
    crossing: Option<Crossing>,
    line: Option<LineKind>,
    /// A junction in name only, see [`plain_junctions`](crate::straight::plain_junctions).
    plain: bool,
    /// Of a junction, the other ways where it begins.
    others: Others,
}

impl Router {
    /// The route to a place ahead on the vehicle's own edge.
    pub(super) fn route_ahead(&self, from: Snap, last: Snap) -> Route {
        let share = self.before(&last) - self.before(&from);
        let time_s = self.graph.edge(from.edge).cost_s * share;
        let shape = self.graph.shape(from.edge);
        let mut points = vec![from.point];
        points.extend(slice_between(shape, from.offset_m, last.offset_m));
        points.push(last.point);
        let lights = self.lights_between(from.edge, from.offset_m, last.offset_m);
        let lights: Vec<_> = lights.map(|m| (0, m)).collect();
        finish(points, time_s, &[], &lights)
    }

    /// The route from `from` to the end of its edge, over the edges of `chain`, and on to `last`.
    pub(super) fn route_over(&self, from: Snap, chain: &[u32], last: Snap) -> Route {
        let g = &self.graph;
        let from_edge = *g.edge(from.edge);
        let time_s = from_edge.cost_s * self.after(&from)
            + chain.iter().map(|&e| g.edge(e).cost_s).sum::<f32>()
            + g.edge(last.edge).cost_s * self.before(&last);
        let mut points = vec![from.point];
        points.extend(slice_between(
            g.shape(from.edge),
            from.offset_m,
            from_edge.length_m,
        ));
        points.push(g.vertex(from_edge.to));
        // Every edge of the route, and the points it has in the line.
        let mut edges = vec![from.edge];
        let mut ranges = vec![(0, points.len() - 1)];
        for &e in chain {
            let first = points.len();
            points.extend_from_slice(g.shape(e));
            edges.push(e);
            ranges.push((first, points.len() - 1));
        }
        let first = points.len();
        points.push(g.vertex(g.edge(last.edge).from));
        points.extend(slice_between(g.shape(last.edge), 0.0, last.offset_m));
        points.push(last.point);
        edges.push(last.edge);
        ranges.push((first, points.len() - 1));
        let steps = self.straighten_steps(&edges, &mut points, &mut ranges);
        let ends: Vec<usize> = ranges.iter().map(|&(_, last)| last).collect();
        let forks = self.forks(&edges, &points, &ends, &steps);
        let line = Line::new(&points);
        let marks = self.marks_of(from, last, &edges, &ranges, &line);
        let lights = self.lights_of(from, last, &edges, &ranges);
        // `finish` drops double points, and `ends` counts them.
        let mut route = finish(points.clone(), time_s, &marks, &lights);
        let straights = self.straights(&edges, &points, &ends, &route.lights_m);
        route.forks = with_straights(forks, straights);
        let told: Vec<f32> = (route.stretches.iter())
            .filter(|s| s.kind != EdgeKind::Junction || s.bend_deg.is_some())
            .map(|s| s.from_m)
            .chain(route.forks.iter().map(|f| f.at_m))
            .collect();
        route.lanes = self.lane_hints(&edges, &points, &ends, &told);
        self.tell_turns_where_they_are(&mut route, &line, &edges, &ends);
        route
    }

    /// Takes the sideways steps between carriageways out of the line of a route, see
    /// [`straighten`], and gives where they were. Roundabouts stay as they are: the way
    /// onto a ring can be sharp.
    fn straighten_steps(
        &self,
        edges: &[u32],
        points: &mut Vec<[f32; 2]>,
        ranges: &mut [(usize, usize)],
    ) -> Vec<Step> {
        let on_road = |k: &usize| {
            let kind = self.graph.edge(edges[*k]).kind;
            matches!(kind, EdgeKind::Road | EdgeKind::Junction)
        };
        let old = std::mem::take(points);
        let mut steps = Vec::new();
        let mut k = 0;
        while k < edges.len() {
            let start = points.len();
            let count = (k..edges.len()).take_while(on_road).count();
            if count == 0 {
                let (first, last) = ranges[k];
                points.extend_from_slice(&old[first..=last]);
                ranges[k] = (start, points.len() - 1);
                k += 1;
                continue;
            }
            let run = &mut ranges[k..k + count];
            let (first, last) = (run[0].0, run[count - 1].1);
            let ends: Vec<usize> = run.iter().map(|&(_, end)| end - first).collect();
            let others = |j: usize, ahead: [f32; 2]| self.other_ways(edges, k + j, ahead);
            let new = straighten(&old[first..=last], &ends, others);
            for (from, to) in run {
                *from = start + new.now[*from - first];
                *to = start + new.now[*to - first];
            }
            points.extend(new.points);
            steps.extend(new.steps.into_iter().map(|step| step.after(start)));
            k += count;
        }
        steps
    }

    /// Begins the turns of `route` in junctions as large as an interchange where the
    /// route turns, and not where the junction begins, which can be some hundred meters
    /// before. The lanes into such a junction go with it, as they are at the turn.
    /// `edges` and `ends` are those of [`Router::forks`].
    fn tell_turns_where_they_are(
        &self,
        route: &mut Route,
        line: &Line,
        edges: &[u32],
        ends: &[usize],
    ) {
        let same = |a: f32, b: f32| (a - b).abs() < 0.1;
        for stretch in &mut route.stretches {
            let is_junction = stretch.kind == EdgeKind::Junction;
            let Some(bend) = stretch.bend_deg.filter(|_| is_junction) else {
                continue;
            };
            let Some((at, bend)) = turns_at(line, stretch.from_m, stretch.to_m, bend) else {
                continue;
            };
            // A junction this long is one edge.
            let taken = (1..edges.len()).find(|&k| {
                self.graph.edge(edges[k]).kind == EdgeKind::Junction
                    && same(line.along[ends[k - 1]], stretch.from_m)
                    && same(line.along[ends[k]], stretch.to_m)
            });
            let Some(taken) = taken.map(|k| edges[k]) else {
                continue;
            };
            // A ramp can run on straight for a while after it has left the road.
            let at = self.last_choice(taken, line, (stretch.from_m, at));
            let hint = (route.lanes.iter()).position(|hint| same(hint.at_m, stretch.from_m));
            if let Some(hint) = hint {
                let into = &mut route.lanes[hint];
                into.at_m = at;
                let span = (stretch.from_m, at);
                if let Some(lanes) = self.lanes_at_turn(taken, &into.lanes, line, span, bend) {
                    into.lanes = lanes;
                }
                if route.lanes[hint].lanes.is_empty() {
                    route.lanes.remove(hint);
                }
            }
            stretch.from_m = at;
            stretch.bend_deg = Some(bend);
        }
    }

    /// What of a route is not plain road. `edges` are all of its edges and `ranges` the points each has in the line.
    fn marks_of(
        &self,
        from: Snap,
        last: Snap,
        edges: &[u32],
        ranges: &[(usize, usize)],
        line: &Line,
    ) -> Vec<Mark> {
        let g = &self.graph;
        // The edges at the ends count when the route drives them whole, as those
        // of the gate it leaves or enters by.
        let (from_edge, last_edge) = (g.edge(from.edge), g.edge(last.edge));
        let is_whole = |edge: &Edge, left_out: f32| {
            matches!(edge.kind, EdgeKind::Junction | EdgeKind::Roundabout)
                && left_out <= MOUTH_M.min(edge.length_m / 2.0)
        };
        let leaves = is_whole(from_edge, from.offset_m);
        let enters = is_whole(last_edge, last_edge.length_m - last.offset_m);
        let whole = usize::from(!leaves)..edges.len() - usize::from(!enters);
        let mut marks = self.marks(edges, ranges, line, whole);
        if self.boards(&from) {
            marks.insert(
                0,
                Mark {
                    kind: from_edge.kind,
                    exit: from_edge.exit,
                    first: ranges[0].0,
                    last: ranges[0].1,
                    off: None,
                    crossing: g.crossing(from.edge),
                    line: g.line_kind(from.edge),
                    plain: false,
                    others: Others::NONE,
                },
            );
        }
        marks
    }

    /// The traffic lights of a route, each by the first point of its edge and the meters from there.
    fn lights_of(
        &self,
        from: Snap,
        last: Snap,
        edges: &[u32],
        ranges: &[(usize, usize)],
    ) -> Vec<(usize, f32)> {
        let mut lights = Vec::new();
        for (k, &e) in edges.iter().enumerate() {
            let after = if k == 0 { from.offset_m } else { 0.0 };
            let before = if k + 1 == edges.len() {
                last.offset_m
            } else {
                f32::INFINITY
            };
            let on_edge = self.lights_between(e, after, before);
            lights.extend(on_edge.map(|m| (ranges[k].0, m)));
        }
        lights
    }

    /// The traffic lights of an edge from `after` to `before` meters along it, in meters from `after`.
    fn lights_between(&self, e: u32, after: f32, before: f32) -> impl Iterator<Item = f32> + '_ {
        lights_along(&self.graph, e)
            .filter(move |m| (after..=before).contains(m))
            .map(move |m| m - after)
    }

    /// The point range of each part of the route that is not plain road. The
    /// edges on the way into a roundabout of several items, round it and out
    /// of it are one part. `whole` are the edges the route drives from end to end.
    fn marks(
        &self,
        edges: &[u32],
        ranges: &[(usize, usize)],
        line: &Line,
        whole: Range<usize>,
    ) -> Vec<Mark> {
        let g = &self.graph;
        let ring = |k: usize| g.edge(edges[k]).kind == EdgeKind::Ring;
        // The turn that leads onto or off a ring, past any joint of no length.
        // The truck's own edge and the destination's are left out.
        let turn = |mut k: usize, step: isize| -> Option<usize> {
            while k > 0 && k + 1 < edges.len() {
                let edge = g.edge(edges[k]);
                if edge.length_m >= 1.0 {
                    return (edge.kind == EdgeKind::Junction && edge.length_m <= RING_TURN_MAX_M)
                        .then_some(k);
                }
                k = k.checked_add_signed(step)?;
            }
            None
        };

        let mut marks = Vec::new();
        let mut covered = 0;
        let mut k = 0;
        while k < edges.len() {
            if !ring(k) {
                k += 1;
                continue;
            }
            let mut end = k;
            while end + 1 < edges.len() && ring(end + 1) {
                end += 1;
            }
            let lead_in = k.checked_sub(1).and_then(|b| turn(b, -1)).unwrap_or(k);
            let lead_out = turn(end + 1, 1).unwrap_or(end);
            let exit = if end + 1 < edges.len() {
                self.exits_passed(&edges[k..=end])
            } else {
                0
            };
            marks.extend(self.plain_marks(edges, ranges, line, covered.max(whole.start)..lead_in));
            marks.push(Mark {
                kind: EdgeKind::Roundabout,
                exit,
                first: ranges[lead_in].0,
                last: ranges[lead_out].1,
                off: (exit > 0).then_some(ranges[end].1),
                crossing: None,
                line: None,
                plain: false,
                others: Others::NONE,
            });
            covered = lead_out + 1;
            k = end + 1;
        }
        marks.extend(self.plain_marks(edges, ranges, line, covered.max(whole.start)..whole.end));
        marks
    }

    /// The marks of single edges.
    fn plain_marks<'a>(
        &'a self,
        edges: &'a [u32],
        ranges: &'a [(usize, usize)],
        line: &'a Line,
        which: Range<usize>,
    ) -> impl Iterator<Item = Mark> + 'a {
        which.filter_map(|k| {
            let edge = self.graph.edge(edges[k]);
            let span = (line.along[ranges[k].0], line.along[ranges[k].1]);
            (edge.kind != EdgeKind::Road).then_some(Mark {
                kind: edge.kind,
                exit: edge.exit,
                first: ranges[k].0,
                last: ranges[k].1,
                off: None,
                crossing: self.graph.crossing(edges[k]),
                line: self.graph.line_kind(edges[k]),
                plain: self.plain[edges[k] as usize],
                others: if edge.kind == EdgeKind::Junction {
                    self.others(edges[k], line, span)
                } else {
                    Others::NONE
                },
            })
        })
    }

    /// How many ways off a ring are passed going along `ring`, the one taken at
    /// its end included.
    fn exits_passed(&self, ring: &[u32]) -> u8 {
        let g = &self.graph;
        let mut count = 0_u8;
        let mut last: Option<[f32; 2]> = None;
        for &e in ring {
            let v = g.edge(e).to;
            let off = g.edges_from(v).any(|o| g.edge(o).kind != EdgeKind::Ring);
            let at = g.vertex(v);
            if off && last.is_none_or(|p| dist(p, at) > SAME_EXIT_M) {
                count = count.saturating_add(1);
                last = Some(at);
            }
        }
        count
    }
}

/// The traffic lights of an edge, in meters along it.
pub(super) fn lights_along(graph: &RouteGraph, e: u32) -> impl Iterator<Item = f32> + '_ {
    let shape = graph.shape(e);
    (graph.lights(e)).map(|point| polyline_length(&shape[..=point as usize]))
}

/// Leaves one of the lights that are one stop, of `lights_m` in order along a way.
pub(super) fn one_light_a_stop(lights_m: &mut Vec<f32>) {
    lights_m.dedup_by(|next, kept| *next - *kept < SAME_LIGHT_M);
}

/// The shape points strictly between `a` and `b` meters along it.
fn slice_between(shape: &[[f32; 2]], a: f32, b: f32) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let mut at = 0.0_f32;
    for w in shape.windows(2) {
        at += dist(w[0], w[1]);
        if at > a && at < b {
            out.push(w[1]);
        }
    }
    out
}

/// The splits of a route and the crossings it goes straight over, in order. A
/// crossing beside a split says less than the split does.
fn with_straights(mut forks: Vec<Fork>, straights: Vec<Fork>) -> Vec<Fork> {
    let splits = forks.len();
    for straight in straights {
        let beside = |fork: &Fork| (fork.at_m - straight.at_m).abs() < SAME_CHOICE_M;
        if !forks[..splits].iter().any(beside) {
            forks.push(straight);
        }
    }
    forks.sort_by(|a, b| a.at_m.total_cmp(&b.at_m));
    forks
}

/// `marks` without the crossings that are no more than a bend: those that are
/// junctions in name only all through, those with nothing but dead ends beside the
/// route, and those gone straight through in a bend of the road past side roads. Any other is kept whole,
/// as the way in and the way out are both needed to tell which way the route
/// turns, and so is a corner or a turn round.
fn with_choice<'a>(marks: &'a [Mark], line: &Line) -> Vec<&'a Mark> {
    let along = &line.along;
    let mut kept: Vec<&Mark> = Vec::with_capacity(marks.len());
    // Where the crossing at the end of `kept` begins, in meters and in `kept`.
    let mut crossing: Option<(f32, usize)> = None;
    let drop_bend = |kept: &mut Vec<&Mark>, first: usize| {
        let Some((start, end)) = kept.get(first).zip(kept.last()) else {
            return;
        };
        let (from, to) = (along[start.first], along[end.last]);
        let crossing = &kept[first..];
        let in_name_only =
            bend_over(line, from, to).abs() < CORNER_DEG && crossing.iter().all(|mark| mark.plain);
        let others = (crossing.iter()).fold(Others::NONE, |all, mark| all.and(mark.others));
        let passed = only_passes(line, from, to, others);
        if in_name_only || passed {
            kept.truncate(first);
        }
    };
    for mark in marks {
        let (from, to) = (along[mark.first], along[mark.last]);
        let joins = mark.kind == EdgeKind::Junction
            && crossing.is_some_and(|(start, _)| {
                let end = kept.last().map_or(start, |last| along[last.last]);
                from - end <= CROSSING_GAP_M && to - start <= CROSSING_REACH_M
            });
        if !joins {
            if let Some((_, first)) = crossing.take() {
                drop_bend(&mut kept, first);
            }
            if mark.kind == EdgeKind::Junction {
                crossing = Some((from, kept.len()));
            }
        }
        kept.push(mark);
    }
    if let Some((_, first)) = crossing {
        drop_bend(&mut kept, first);
    }
    kept
}

/// The route along `points`, but for its forks and lanes.
fn finish(
    mut points: Vec<[f32; 2]>,
    time_s: f32,
    marks: &[Mark],
    lights: &[(usize, f32)],
) -> Route {
    // Meters along the route at each point, before the duplicates go: they
    // are less than a centimeter apart, so the distances stay the same.
    let line = Line::new(&points);
    let along = &line.along;
    let stretches = with_choice(marks, &line).into_iter().map(|mark| Stretch {
        kind: mark.kind,
        exit: mark.exit,
        from_m: along[mark.first],
        to_m: along[mark.last],
        bend_deg: None,
        off_m: mark.off.map(|point| along[point]),
        crossing: mark.crossing,
        line: mark.line,
    });
    let stretches = with_turns(&line, stretches);
    let mut lights_m: Vec<f32> = lights.iter().map(|&(i, m)| along[i] + m).collect();
    one_light_a_stop(&mut lights_m);
    points.dedup_by(|a, b| dist(*a, *b) < 0.01);
    let length_m = polyline_length(&points);
    Route {
        points,
        length_m,
        time_s,
        stretches,
        forks: Vec::new(),
        lights_m,
        lanes: Vec::new(),
    }
}
