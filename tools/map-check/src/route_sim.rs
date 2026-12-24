//! `map-check route-sim <graph.cabroute> [--mode M] [--count N] [--seed S] [--save FILE] [--compare FILE]`:
//! routes between random places, the way jobs go from one company to another,
//! and measures what a driver would notice.
//!
//! The pairs depend only on the seed and the places of the graph, so a run
//! after a change to the graph or the router can be compared with a run
//! before it: `--save` writes one line per pair, `--compare` reads such a file
//! and says which routes were lost, which got longer or slower, and which
//! changed most. Starting and ending use the same radii as the server.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::process::ExitCode;
use std::time::Instant;

use map_route::{
    EdgeKind, Fork, Place, RoadClass, Route, RouteGraph, RouteMode, Router, Side, SnapOptions,
    Stretch,
};

/// The server's own radii (`companion-server::navigation`).
const ORIGIN_RADIUS_M: f32 = 150.0;
const DESTINATION_RADIUS_M: f32 = 150.0;
const DESTINATION_SLACK_M: f32 = 3.0;
/// Pairs closer than this are not a route worth checking.
const MIN_STRAIGHT_M: f32 = 1000.0;
/// A step longer than this between neighbouring route points is a ferry or
/// train line.
const LINE_STEP_M: f32 = 2000.0;
/// Two route segments this close, running opposite ways, are the same road
/// driven twice.
const RETRACE_NEAR_M: f32 = 4.0;
/// Segments this far apart along the route are not just a tight curve.
const RETRACE_ALONG_M: f32 = 30.0;
/// A change smaller than this is not reported by `--compare`.
const CHANGE_FRACTION: f32 = 0.05;

/// What one pair of places came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// `None`: no way found.
    pub found: Option<Found>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub length_m: f32,
    pub time_s: f32,
    /// Meters of the route that drive back over road already driven.
    pub retrace_m: f32,
    /// Meters on ferry and train lines.
    pub line_m: f32,
}

/// A small generator, so the pairs do not depend on a crate or its version.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A route segment as `retrace` remembers it: its middle, its direction and
/// the meters along the route at its middle.
type Segment = ([f32; 2], [f32; 2], f32);

/// How many meters of `points` drive back over road already driven, and how
/// many separate stretches that is.
pub fn retrace(points: &[[f32; 2]]) -> (f32, usize) {
    const CELL: f32 = 8.0;
    let cell_of = |p: [f32; 2]| ((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<Segment>> = HashMap::new();
    let (mut total, mut events, mut inside) = (0.0_f32, 0_usize, false);
    let mut along = 0.0_f32;
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 0.5 {
            along += len;
            continue;
        }
        let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        let dir = [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len];
        let at = along + len / 2.0;
        let (cx, cz) = cell_of(mid);
        let mut again = false;
        'search: for ix in cx - 1..=cx + 1 {
            for iz in cz - 1..=cz + 1 {
                for &(m, d, a) in grid.get(&(ix, iz)).into_iter().flatten() {
                    if at - a > RETRACE_ALONG_M
                        && dist(m, mid) < RETRACE_NEAR_M
                        && dir[0] * d[0] + dir[1] * d[1] < -0.9
                    {
                        again = true;
                        break 'search;
                    }
                }
            }
        }
        if again {
            total += len;
            if !inside {
                events += 1;
            }
        }
        inside = again;
        grid.entry((cx, cz)).or_default().push((mid, dir, at));
        along += len;
    }
    (total, events)
}

/// The point `s` meters along `points`.
fn point_at(points: &[[f32; 2]], along: &[f32], s: f32) -> [f32; 2] {
    let i = along
        .partition_point(|&a| a <= s)
        .clamp(1, points.len() - 1);
    let span = along[i] - along[i - 1];
    let t = if span <= 0.0 {
        0.0
    } else {
        ((s - along[i - 1]) / span).clamp(0.0, 1.0)
    };
    [
        points[i - 1][0] + (points[i][0] - points[i - 1][0]) * t,
        points[i - 1][1] + (points[i][1] - points[i - 1][1]) * t,
    ]
}

/// Clockwise degrees from north (up is -z) of the way from `a` to `b`.
fn bearing(a: [f32; 2], b: [f32; 2]) -> f32 {
    (f32::atan2(b[0] - a[0], -(b[1] - a[1])).to_degrees() + 360.0) % 360.0
}

/// A stretch with its neighbours merged in, as the app keeps it.
struct Span {
    kind: EdgeKind,
    from: f32,
    to: f32,
    last_from: f32,
    floor: f32,
    ceiling: f32,
}

/// How many maneuvers the app would announce on a route: the rule of
/// `GuidanceRoute.atStretches` in the Android core (junctions within 30 m are
/// one, up to 60 m in all and unless they turn opposite ways; one counts when the road turns 30 degrees or more between 30 m before
/// it and 30 m after it; every roundabout and turn round counts, and every
/// ferry or train passage, lines within 30 m being one). A check of the rule on
/// real roads, not the app's code.
pub fn maneuvers(points: &[[f32; 2]], stretches: &[Stretch]) -> usize {
    const MERGE_M: f32 = 30.0;
    const APPROACH_M: f32 = 30.0;
    const MIN_DEGREES: f32 = 30.0;
    const FROM_ENDS_M: f32 = 20.0;
    const MIN_APPROACH_M: f32 = 5.0;
    const TANGENT_M: f32 = 3.0;
    const MERGE_SPAN_M: f32 = 60.0;
    if points.len() < 2 {
        return 0;
    }
    let mut along = vec![0.0_f32];
    for w in points.windows(2) {
        along.push(along.last().copied().unwrap_or(0.0) + dist(w[0], w[1]));
    }
    let total = along[along.len() - 1];
    let entry = |from: f32, to: f32| {
        bearing(
            point_at(points, &along, from),
            point_at(points, &along, to.min(from + TANGENT_M)),
        )
    };
    let exit = |from: f32, to: f32| {
        bearing(
            point_at(points, &along, from.max(to - TANGENT_M)),
            point_at(points, &along, to),
        )
    };
    let change = |before: f32, after: f32| (after - before + 540.0) % 360.0 - 180.0;
    let own = |from: f32, to: f32| change(entry(from, to), exit(from, to));
    // With neighbouring junctions merged, and neighbouring lines.
    let mut spans: Vec<Span> = Vec::new();
    for s in stretches {
        let mut floor = 0.0;
        if let Some(last) = spans.last_mut()
            && matches!(s.kind, EdgeKind::Junction | EdgeKind::Line)
            && last.kind == s.kind
            && s.from_m - last.to <= MERGE_M
            && (s.kind != EdgeKind::Junction || s.to_m - last.from <= MERGE_SPAN_M)
        {
            let (a, b) = (own(last.last_from, last.to), own(s.from_m, s.to_m));
            let opposite = s.kind == EdgeKind::Junction
                && a.abs() >= MIN_DEGREES
                && b.abs() >= MIN_DEGREES
                && (a > 0.0) != (b > 0.0);
            if !opposite {
                last.last_from = s.from_m;
                last.to = s.to_m;
                continue;
            }
            floor = last.to;
            last.ceiling = s.from_m;
        }
        spans.push(Span {
            kind: s.kind,
            from: s.from_m,
            to: s.to_m,
            last_from: s.from_m,
            floor,
            ceiling: total,
        });
    }
    let mut count = 0;
    for span in spans {
        let Span { kind, from, to, .. } = span;
        if kind == EdgeKind::UTurn && (from < FROM_ENDS_M || from > total - FROM_ENDS_M) {
            continue;
        }
        match kind {
            EdgeKind::Roundabout | EdgeKind::UTurn | EdgeKind::Line => count += 1,
            // A route gives a whole ring as one roundabout.
            EdgeKind::Ring => {}
            EdgeKind::Junction => {
                let start = span.floor.max(from - APPROACH_M);
                let end = span.ceiling.min(to + APPROACH_M);
                let before = if from - start < MIN_APPROACH_M {
                    entry(from, to)
                } else {
                    bearing(
                        point_at(points, &along, start.max(0.0)),
                        point_at(points, &along, from),
                    )
                };
                let after = if end - to < MIN_APPROACH_M {
                    exit(from, to)
                } else {
                    bearing(
                        point_at(points, &along, to),
                        point_at(points, &along, end.min(total)),
                    )
                };
                if change(before, after).abs() >= MIN_DEGREES {
                    count += 1;
                }
            }
            EdgeKind::Road => {}
        }
    }
    count
}

fn line_meters(points: &[[f32; 2]]) -> f32 {
    points
        .windows(2)
        .map(|w| dist(w[0], w[1]))
        .filter(|d| *d > LINE_STEP_M)
        .sum()
}

fn found_of(route: &Route) -> Found {
    Found {
        length_m: route.length_m,
        time_s: route.time_s,
        retrace_m: retrace(&route.points).0,
        line_m: line_meters(&route.points),
    }
}

/// The pairs of places for `seed`: companies to companies when the graph has
/// at least two, else any places.
fn pairs(places: &[Place], count: usize, seed: u64) -> Vec<([f32; 2], [f32; 2])> {
    let companies: Vec<&Place> = places.iter().filter(|p| p.company != 0).collect();
    let pool: Vec<&Place> = if companies.len() >= 2 {
        companies
    } else {
        places.iter().collect()
    };
    let mut out = Vec::new();
    if pool.len() < 2 {
        return out;
    }
    let mut rng = Rng(seed | 1);
    let mut guard = count * 50;
    while out.len() < count && guard > 0 {
        guard -= 1;
        let (a, b) = (pool[rng.below(pool.len())], pool[rng.below(pool.len())]);
        if dist(a.position, b.position) >= MIN_STRAIGHT_M {
            out.push((a.position, b.position));
        }
    }
    out
}

/// Why a pair has no route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    NoRoadAtStart,
    NoRoadAtEnd,
    /// The roads at the start are not in the main network (a yard with no way out, an island).
    StartOutside,
    EndOutside,
    BothOutside,
    /// Both ends are in the main network and there is still no way: a bug.
    Unexplained,
}

/// The largest strongly connected component of the graph, per vertex.
struct Network {
    component: Vec<u32>,
    sizes: Vec<usize>,
    main: u32,
}

impl Network {
    fn of(graph: &RouteGraph) -> Self {
        let (component, sizes) = crate::route::strong_components(graph);
        let main = sizes
            .iter()
            .enumerate()
            .max_by_key(|(_, size)| **size)
            .map_or(0, |(i, _)| i as u32);
        Self {
            component,
            sizes,
            main,
        }
    }

    fn holds(&self, router: &Router, snaps: &[map_route::Snap]) -> bool {
        snaps
            .iter()
            .any(|s| self.component[router.graph().edge(s.edge).from as usize] == self.main)
    }
}

/// What one pair of places came to, and what it took to find out.
struct PairResult {
    outcome: Outcome,
    failure: Option<Failure>,
    stretches: Vec<Stretch>,
    /// The route's length and how many maneuvers the app would announce on it.
    announced: Option<(f32, usize)>,
    /// The splits of the route where a side is named, and the crossings it goes
    /// straight over.
    forks: usize,
    straights: usize,
    /// The junctions where the lane to use is named.
    lanes: usize,
    /// The traffic lights it comes to, and the meters of its road on highways and on divided roads.
    lights: usize,
    highway_m: f32,
    divided_m: f32,
    ms: f64,
}

/// How many meters of a route are on highways and on divided roads: the road under the middle of each
/// piece of its line, in the direction of the line.
fn on_large_roads(router: &Router, points: &[[f32; 2]]) -> (f32, f32) {
    let (mut highway, mut divided) = (0.0, 0.0);
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        if !(1.0..LINE_STEP_M).contains(&len) {
            continue;
        }
        let along = |i: usize| (w[1][i] - w[0][i]) / len;
        let options = SnapOptions {
            radius_m: 1.0,
            heading: Some([along(0), along(1)]),
        };
        let middle = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        match router
            .snap(middle, options)
            .map(|s| router.graph().edge(s.edge).class)
        {
            Some(RoadClass::Highway) => highway += len,
            Some(RoadClass::Divided) => divided += len,
            _ => {}
        }
    }
    (highway, divided)
}

/// The length of a route with its turns round, which have none of their own: without them, the
/// start that faces the wrong way in a dead end would win.
fn driven_m(route: &Route) -> f32 {
    const TURN_ROUND_M: f32 = 1000.0;
    let rounds = route.stretches.iter().filter(|s| s.kind == EdgeKind::UTurn);
    route.length_m + rounds.count() as f32 * TURN_ROUND_M
}

/// Both ways of the road at the start are tried (no truck, so no heading), the
/// shortest route wins in that mode and the quickest in the others.
fn run_pair(
    router: &Router,
    network: &Network,
    mode: RouteMode,
    from: [f32; 2],
    to: [f32; 2],
) -> PairResult {
    let started = Instant::now();
    let starts: Vec<_> = router
        .snap_all(from, ORIGIN_RADIUS_M, DESTINATION_SLACK_M)
        .into_iter()
        .take(4)
        .collect();
    let ends = router.snap_all(to, DESTINATION_RADIUS_M, DESTINATION_SLACK_M);
    let best: Option<Route> = starts
        .iter()
        .filter_map(|&start| router.route(start, &ends, mode))
        .min_by(|a, b| match mode {
            RouteMode::Shortest => driven_m(a).total_cmp(&driven_m(b)),
            RouteMode::Best | RouteMode::SmallRoads => a.time_s.total_cmp(&b.time_s),
        });
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let failure = if best.is_some() {
        None
    } else if starts.is_empty() {
        Some(Failure::NoRoadAtStart)
    } else if ends.is_empty() {
        Some(Failure::NoRoadAtEnd)
    } else {
        Some(
            match (network.holds(router, &starts), network.holds(router, &ends)) {
                (false, false) => Failure::BothOutside,
                (false, true) => Failure::StartOutside,
                (true, false) => Failure::EndOutside,
                (true, true) => Failure::Unexplained,
            },
        )
    };
    let choices = best.as_ref().map_or(&[][..], |r| &r.forks);
    let straight = |f: &&Fork| f.side == Side::Straight;
    let straights = choices.iter().filter(straight).count();
    let (highway_m, divided_m) =
        (best.as_ref()).map_or((0.0, 0.0), |r| on_large_roads(router, &r.points));
    PairResult {
        outcome: Outcome {
            from,
            to,
            found: best.as_ref().map(found_of),
        },
        failure,
        stretches: best
            .as_ref()
            .map(|r| r.stretches.clone())
            .unwrap_or_default(),
        announced: best
            .as_ref()
            .map(|r| (r.length_m, maneuvers(&r.points, &r.stretches))),
        forks: choices.len() - straights,
        straights,
        lanes: best.as_ref().map_or(0, |r| r.lanes.len()),
        lights: best.as_ref().map_or(0, |r| r.lights_m.len()),
        highway_m,
        divided_m,
        ms,
    }
}

fn format_outcome(i: usize, o: &Outcome) -> String {
    match o.found {
        Some(f) => format!(
            "{i}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
            o.from[0], o.from[1], o.to[0], o.to[1], f.length_m, f.time_s, f.retrace_m, f.line_m
        ),
        None => format!(
            "{i}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t-",
            o.from[0], o.from[1], o.to[0], o.to[1]
        ),
    }
}

fn parse_outcome(line: &str) -> Option<(usize, Outcome)> {
    let cells: Vec<&str> = line.split('\t').collect();
    let num = |i: usize| cells.get(i)?.parse::<f32>().ok();
    let index = cells.first()?.parse::<usize>().ok()?;
    let (from, to) = ([num(1)?, num(2)?], [num(3)?, num(4)?]);
    let found = if cells.get(5) == Some(&"-") {
        None
    } else {
        Some(Found {
            length_m: num(5)?,
            time_s: num(6)?,
            retrace_m: num(7)?,
            line_m: num(8)?,
        })
    };
    Some((index, Outcome { from, to, found }))
}

fn percentile(sorted: &[f32], q: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

struct Args {
    graph: String,
    mode: RouteMode,
    count: usize,
    seed: u64,
    save: Option<String>,
    compare: Option<String>,
}

fn parse_args(args: &[&String]) -> Result<Args, String> {
    let mut out = Args {
        graph: String::new(),
        mode: RouteMode::Best,
        count: 300,
        seed: 7,
        save: None,
        compare: None,
    };
    let mut iter = args.iter().map(|s| s.as_str());
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().ok_or(format!("{name} needs a value"));
        match arg {
            "--mode" => {
                out.mode = match value("--mode")? {
                    "best" => RouteMode::Best,
                    "shortest" => RouteMode::Shortest,
                    "small-roads" => RouteMode::SmallRoads,
                    _ => return Err("--mode must be best, shortest or small-roads".into()),
                };
            }
            "--count" => {
                out.count = value("--count")?
                    .parse()
                    .map_err(|_| "--count must be a number")?;
            }
            "--seed" => {
                out.seed = value("--seed")?
                    .parse()
                    .map_err(|_| "--seed must be a number")?;
            }
            "--save" => out.save = Some(value("--save")?.to_owned()),
            "--compare" => out.compare = Some(value("--compare")?.to_owned()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other if out.graph.is_empty() => out.graph = other.to_owned(),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    if out.graph.is_empty() {
        return Err("route-sim needs a graph".into());
    }
    Ok(out)
}

pub fn run(args: &[&String]) -> Result<ExitCode, String> {
    let args = parse_args(args)?;
    let bytes = std::fs::read(&args.graph).map_err(|e| format!("{}: {e}", args.graph))?;
    let graph = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{}: {e}", args.graph))?;
    let map_id = graph.source_map_id.clone();
    let router_places: Vec<Place> = graph.places().to_vec();
    let network = Network::of(&graph);
    let router = Router::new(graph);
    let chosen = pairs(&router_places, args.count, args.seed);
    if chosen.is_empty() {
        return Err("the graph has too few places to pair".into());
    }

    let mut outcomes = Vec::with_capacity(chosen.len());
    let mut millis: Vec<f32> = Vec::new();
    let mut failures: Vec<Failure> = Vec::new();
    let mut stretches: Vec<Stretch> = Vec::new();
    let mut announced: Vec<(f32, usize)> = Vec::new();
    let (mut forks, mut straights, mut lanes) = (0_usize, 0_usize, 0_usize);
    let (mut lights, mut highway_m, mut divided_m) = (0_usize, 0.0_f64, 0.0_f64);
    for &(from, to) in &chosen {
        let result = run_pair(&router, &network, args.mode, from, to);
        lights += result.lights;
        highway_m += f64::from(result.highway_m);
        divided_m += f64::from(result.divided_m);
        announced.extend(result.announced);
        forks += result.forks;
        straights += result.straights;
        lanes += result.lanes;
        millis.push(result.ms as f32);
        outcomes.push(result.outcome);
        failures.extend(result.failure);
        stretches.extend(result.stretches);
    }

    report(&outcomes, &failures, &mut millis, args.seed, &map_id);
    kinds_report(&stretches, &announced);
    println!(
        "  splits where a side is named: {:.1} per route, crossings gone straight over: {:.1}",
        forks as f64 / announced.len().max(1) as f64,
        straights as f64 / announced.len().max(1) as f64
    );
    println!(
        "  junctions where the lane is named: {:.1} per route",
        lanes as f64 / announced.len().max(1) as f64
    );
    let total_m = announced
        .iter()
        .map(|(m, _)| f64::from(*m))
        .sum::<f64>()
        .max(1.0);
    println!(
        "  traffic lights: {:.1} per route; on highways {:.1}% of the way, on divided roads {:.1}%",
        lights as f64 / announced.len().max(1) as f64,
        highway_m * 100.0 / total_m,
        divided_m * 100.0 / total_m
    );
    census(&router, &network, &router_places);

    if let Some(path) = &args.save {
        let mut text = format!(
            "# route-sim map {map_id} seed {} count {}\n",
            args.seed,
            outcomes.len()
        );
        for (i, o) in outcomes.iter().enumerate() {
            text.push_str(&format_outcome(i, o));
            text.push('\n');
        }
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
        println!("saved {} routes to {path}", outcomes.len());
    }
    if let Some(path) = &args.compare {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        return Ok(compare(&outcomes, &text));
    }
    Ok(ExitCode::SUCCESS)
}

fn report(outcomes: &[Outcome], failures: &[Failure], millis: &mut [f32], seed: u64, map_id: &str) {
    let found: Vec<(&Outcome, Found)> = outcomes
        .iter()
        .filter_map(|o| o.found.map(|f| (o, f)))
        .collect();
    println!(
        "route-sim: {} pairs, seed {seed}, map {map_id}",
        outcomes.len()
    );
    println!("  routes found: {} of {}", found.len(), outcomes.len());
    let count = |f: Failure| failures.iter().filter(|x| **x == f).count();
    if !failures.is_empty() {
        println!(
            "  no way: no road at the start {}, no road at the end {}, start outside the main network {}, end outside {}, both outside {}, both inside {}",
            count(Failure::NoRoadAtStart),
            count(Failure::NoRoadAtEnd),
            count(Failure::StartOutside),
            count(Failure::EndOutside),
            count(Failure::BothOutside),
            count(Failure::Unexplained)
        );
    }
    for o in outcomes.iter().filter(|o| o.found.is_none()).take(5) {
        println!(
            "    no way: x {:.0} z {:.0} to x {:.0} z {:.0}",
            o.from[0], o.from[1], o.to[0], o.to[1]
        );
    }
    if found.is_empty() {
        return;
    }
    let mut lengths: Vec<f32> = found.iter().map(|(_, f)| f.length_m / 1000.0).collect();
    lengths.sort_by(f32::total_cmp);
    println!(
        "  length km: median {:.0}, 90% {:.0}, longest {:.0}",
        percentile(&lengths, 0.5),
        percentile(&lengths, 0.9),
        percentile(&lengths, 1.0)
    );
    let mut times: Vec<f32> = found.iter().map(|(_, f)| f.time_s / 60.0).collect();
    times.sort_by(f32::total_cmp);
    println!(
        "  time min: median {:.0}, 90% {:.0}, longest {:.0}",
        percentile(&times, 0.5),
        percentile(&times, 0.9),
        percentile(&times, 1.0)
    );
    // Over the straight line, without the ferry and train lines, which the
    // route may rightly cross at an angle.
    let mut ratios: Vec<(f32, &Outcome, Found)> = found
        .iter()
        .filter(|(_, f)| f.line_m == 0.0)
        .map(|&(o, f)| (f.length_m / dist(o.from, o.to), o, f))
        .collect();
    ratios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let only: Vec<f32> = ratios.iter().map(|r| r.0).collect();
    println!(
        "  length over the straight line (no ferry): median {:.2}, 90% {:.2}, worst {:.2}",
        percentile(&only, 0.5),
        percentile(&only, 0.9),
        percentile(&only, 1.0)
    );
    for (ratio, o, f) in ratios.iter().rev().take(3) {
        println!(
            "    x {:.0} z {:.0} to x {:.0} z {:.0}: {:.0} km for {:.0} km straight ({ratio:.2})",
            o.from[0],
            o.from[1],
            o.to[0],
            o.to[1],
            f.length_m / 1000.0,
            dist(o.from, o.to) / 1000.0
        );
    }
    let with_line = found.iter().filter(|(_, f)| f.line_m > 0.0).count();
    println!("  routes with a ferry or train line: {with_line}");
    let mut speeds: Vec<f32> = found
        .iter()
        .filter(|(_, f)| f.time_s > 0.0)
        .map(|(_, f)| f.length_m / f.time_s * 3.6)
        .collect();
    speeds.sort_by(f32::total_cmp);
    println!(
        "  mean speed km/h (length over estimated time): median {:.0}, 10% {:.0}, 90% {:.0}",
        percentile(&speeds, 0.5),
        percentile(&speeds, 0.1),
        percentile(&speeds, 0.9)
    );
    let retraced: Vec<&(&Outcome, Found)> =
        found.iter().filter(|(_, f)| f.retrace_m > 20.0).collect();
    println!(
        "  routes that drive back over their own road for more than 20 m: {} ({:.1}%)",
        retraced.len(),
        retraced.len() as f64 * 100.0 / found.len() as f64
    );
    let mut worst = retraced;
    worst.sort_by(|a, b| b.1.retrace_m.total_cmp(&a.1.retrace_m));
    for (o, f) in worst.into_iter().take(3) {
        println!(
            "    x {:.0} z {:.0} to x {:.0} z {:.0}: {:.0} m retraced of {:.1} km",
            o.from[0],
            o.from[1],
            o.to[0],
            o.to[1],
            f.retrace_m,
            f.length_m / 1000.0
        );
    }
    millis.sort_by(f32::total_cmp);
    println!(
        "  search time ms: median {:.0}, 90% {:.0}, slowest {:.0}",
        percentile(millis, 0.5),
        percentile(millis, 0.9),
        percentile(millis, 1.0)
    );
}

/// What the routes pass through: junctions, roundabouts and the exit numbers
/// of the roundabouts, lines, turns round.
fn kinds_report(stretches: &[Stretch], announced: &[(f32, usize)]) {
    let routes = announced.len();
    let count = |k: EdgeKind| stretches.iter().filter(|s| s.kind == k).count();
    let per = |n: usize| n as f64 / routes.max(1) as f64;
    println!(
        "  passes per route: {:.1} junctions, {:.1} roundabouts, {:.2} lines, {:.2} turns round",
        per(count(EdgeKind::Junction)),
        per(count(EdgeKind::Roundabout)),
        per(count(EdgeKind::Line)),
        per(count(EdgeKind::UTurn))
    );
    let mut per_10_km: Vec<f32> = announced
        .iter()
        .filter(|(m, _)| *m >= 2000.0)
        .map(|(m, n)| *n as f32 * 10_000.0 / m)
        .collect();
    per_10_km.sort_by(f32::total_cmp);
    println!(
        "  maneuvers the app would announce per 10 km (routes of 2 km or more): median {:.1}, 90% {:.1}, most {:.1}",
        percentile(&per_10_km, 0.5),
        percentile(&per_10_km, 0.9),
        percentile(&per_10_km, 1.0)
    );
    let mut exits = [0_usize; 6];
    for s in stretches.iter().filter(|s| s.kind == EdgeKind::Roundabout) {
        exits[usize::from(s.exit).min(5)] += 1;
    }
    println!(
        "  roundabout exits taken: unknown {}, 1st {}, 2nd {}, 3rd {}, 4th {}, 5th or later {}",
        exits[0], exits[1], exits[2], exits[3], exits[4], exits[5]
    );
}

/// Every place of the graph against the road network: how many have a road
/// within the destination radius, and how many of those are in the main
/// network (a place outside it cannot be routed to or from).
fn census(router: &Router, network: &Network, places: &[Place]) {
    for (name, wanted) in [("companies", true), ("cities", false)] {
        let list: Vec<&Place> = places
            .iter()
            .filter(|p| (p.company != 0) == wanted)
            .collect();
        if list.is_empty() {
            continue;
        }
        let (mut no_road, mut inside) = (0_usize, 0_usize);
        // How far the nearest road is from each place that has one, and what kind of edge it is.
        let mut gaps: Vec<f32> = Vec::new();
        let mut kinds: HashMap<&'static str, usize> = HashMap::new();
        // Component size of the places that are outside, and a few examples.
        let mut outside: Vec<(usize, [f32; 2])> = Vec::new();
        for place in &list {
            let snaps = router.snap_all(place.position, DESTINATION_RADIUS_M, DESTINATION_SLACK_M);
            if snaps.is_empty() {
                no_road += 1;
            } else if network.holds(router, &snaps) {
                inside += 1;
                gaps.push(snaps[0].distance_m);
                let kind = match router.graph().edge(snaps[0].edge).kind {
                    EdgeKind::Road => "road",
                    EdgeKind::Junction => "junction",
                    EdgeKind::Roundabout => "roundabout",
                    EdgeKind::Line => "ferry or train",
                    EdgeKind::UTurn => "turn round",
                    EdgeKind::Ring => "roundabout piece",
                };
                *kinds.entry(kind).or_default() += 1;
            } else {
                let c = network.component[router.graph().edge(snaps[0].edge).from as usize];
                outside.push((network.sizes[c as usize], place.position));
            }
        }
        let pct = |n: usize| n as f64 * 100.0 / list.len() as f64;
        println!(
            "  {name}: {} places; in the main network {inside} ({:.1}%), no road within {DESTINATION_RADIUS_M:.0} m {no_road} ({:.1}%), on a road outside the main network {} ({:.1}%)",
            list.len(),
            pct(inside),
            pct(no_road),
            outside.len(),
            pct(outside.len())
        );
        if !gaps.is_empty() {
            gaps.sort_by(f32::total_cmp);
            let at = |q: usize| gaps[(gaps.len() * q / 100).min(gaps.len() - 1)];
            let mut kinds: Vec<_> = kinds.into_iter().collect();
            kinds.sort_by_key(|k| Reverse(k.1));
            println!(
                "    nearest road of those in the main network: median {:.0} m, 90% {:.0} m, 99% {:.0} m, over 50 m {}; the edge there is {}",
                at(50),
                at(90),
                at(99),
                gaps.iter().filter(|g| **g > 50.0).count(),
                kinds
                    .iter()
                    .map(|(k, n)| format!("{k} {n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if !outside.is_empty() {
            let band =
                |lo: usize, hi: usize| outside.iter().filter(|(n, _)| *n >= lo && *n < hi).count();
            println!(
                "    size of the piece they sit on, in vertices: under 5: {}, 5 to 49: {}, 50 to 499: {}, 500 or more: {}",
                band(0, 5),
                band(5, 50),
                band(50, 500),
                band(500, usize::MAX)
            );
            outside.sort_by_key(|o| std::cmp::Reverse(o.0));
            for (n, p) in outside.iter().take(4) {
                println!(
                    "    e.g. x {:.0} z {:.0} on a piece of {n} vertices",
                    p[0], p[1]
                );
            }
        }
    }
}

/// Says how the routes of this run differ from a saved one. Fails (exit code
/// 1) when a route that was found is now lost.
fn compare(now: &[Outcome], saved_text: &str) -> ExitCode {
    let mut saved: HashMap<usize, Outcome> = HashMap::new();
    for line in saved_text.lines().filter(|l| !l.starts_with('#')) {
        if let Some((i, o)) = parse_outcome(line) {
            saved.insert(i, o);
        }
    }
    let (mut same_pair, mut lost, mut gained) = (0, 0, 0);
    let (mut longer, mut shorter, mut slower, mut quicker) = (0, 0, 0, 0);
    let mut moves: Vec<(f32, usize)> = Vec::new();
    let (mut now_total, mut then_total) = (0.0_f64, 0.0_f64);
    for (i, o) in now.iter().enumerate() {
        let Some(before) = saved.get(&i) else {
            continue;
        };
        if dist(before.from, o.from) > 1.0 || dist(before.to, o.to) > 1.0 {
            continue; // not the same pair: the places changed
        }
        same_pair += 1;
        match (before.found, o.found) {
            (Some(_), None) => lost += 1,
            (None, Some(_)) => gained += 1,
            (Some(a), Some(b)) => {
                then_total += f64::from(a.length_m);
                now_total += f64::from(b.length_m);
                let dl = (b.length_m - a.length_m) / a.length_m.max(1.0);
                let dt = (b.time_s - a.time_s) / a.time_s.max(1.0);
                if dl > CHANGE_FRACTION {
                    longer += 1;
                } else if dl < -CHANGE_FRACTION {
                    shorter += 1;
                }
                if dt > CHANGE_FRACTION {
                    slower += 1;
                } else if dt < -CHANGE_FRACTION {
                    quicker += 1;
                }
                if dl.abs() > CHANGE_FRACTION || dt.abs() > CHANGE_FRACTION {
                    moves.push((dl.abs().max(dt.abs()), i));
                }
            }
            (None, None) => {}
        }
    }
    println!("compared with the saved run: {same_pair} pairs the same");
    println!("  lost {lost}, gained {gained}");
    println!(
        "  longer than {:.0}%: {longer}, shorter: {shorter}; slower: {slower}, quicker: {quicker}",
        CHANGE_FRACTION * 100.0
    );
    if then_total > 0.0 {
        println!(
            "  total length of routes found in both: {:.1}% of before",
            now_total * 100.0 / then_total
        );
    }
    moves.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, i) in moves.into_iter().take(5) {
        let (before, o) = (&saved[&i], &now[i]);
        if let (Some(a), Some(b)) = (before.found, o.found) {
            println!(
                "    x {:.0} z {:.0} to x {:.0} z {:.0}: {:.1} km {:.0} min -> {:.1} km {:.0} min",
                o.from[0],
                o.from[1],
                o.to[0],
                o.to[1],
                a.length_m / 1000.0,
                a.time_s / 60.0,
                b.length_m / 1000.0,
                b.time_s / 60.0
            );
        }
    }
    if lost > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_that_goes_out_and_back_on_one_road_retraces_it() {
        // 200 m east, then the same 200 m west, in 10 m steps.
        let mut points: Vec<[f32; 2]> = (0..=20).map(|i| [i as f32 * 10.0, 0.0]).collect();
        points.extend((0..20).rev().map(|i| [i as f32 * 10.0, 0.0]));
        let (meters, events) = retrace(&points);
        assert!(meters > 150.0, "{meters}");
        assert_eq!(events, 1);
    }

    #[test]
    fn two_parallel_carriageways_and_a_tight_curve_are_not_a_retrace() {
        // Out on one carriageway, back on another 12 m to the side.
        let mut points: Vec<[f32; 2]> = (0..=20).map(|i| [i as f32 * 10.0, 0.0]).collect();
        points.extend((0..=20).rev().map(|i| [i as f32 * 10.0, 12.0]));
        assert_eq!(retrace(&points).0, 0.0);
        // A hairpin whose two legs are close together but far in route length
        // from each other only when the loop is long: a short one is a curve.
        let curve = [
            [0.0, 0.0],
            [10.0, 0.0],
            [20.0, 3.0],
            [10.0, 6.0],
            [0.0, 6.0],
        ];
        assert_eq!(retrace(&curve).0, 0.0);
    }

    #[test]
    fn the_same_seed_gives_the_same_pairs_and_another_seed_others() {
        let places: Vec<Place> = (0..50)
            .map(|i| Place {
                city: 1,
                company: 100 + i as u64,
                position: [i as f32 * 900.0, (i * 7 % 13) as f32 * 1500.0],
            })
            .collect();
        let a = pairs(&places, 20, 7);
        assert_eq!(a, pairs(&places, 20, 7));
        assert_ne!(a, pairs(&places, 20, 8));
        assert_eq!(a.len(), 20);
        assert!(a.iter().all(|(p, q)| dist(*p, *q) >= MIN_STRAIGHT_M));
    }

    #[test]
    fn a_saved_line_reads_back_as_written() {
        let found = Outcome {
            from: [1.0, 2.0],
            to: [3.0, 4.0],
            found: Some(Found {
                length_m: 5000.0,
                time_s: 400.0,
                retrace_m: 12.0,
                line_m: 0.0,
            }),
        };
        let none = Outcome {
            found: None,
            ..found.clone()
        };
        for (i, o) in [(0, &found), (9, &none)] {
            let (j, back) = parse_outcome(&format_outcome(i, o)).unwrap();
            assert_eq!((j, &back), (i, o));
        }
        assert!(parse_outcome("not a line").is_none());
    }

    #[test]
    fn comparing_names_a_lost_route_and_fails() {
        let ok = Outcome {
            from: [0.0, 0.0],
            to: [5000.0, 0.0],
            found: Some(Found {
                length_m: 5000.0,
                time_s: 300.0,
                retrace_m: 0.0,
                line_m: 0.0,
            }),
        };
        let saved = format!("# header\n{}\n", format_outcome(0, &ok));
        assert_eq!(
            compare(std::slice::from_ref(&ok), &saved),
            ExitCode::SUCCESS
        );
        let lost = Outcome { found: None, ..ok };
        assert_eq!(compare(&[lost], &saved), ExitCode::from(1));
    }
}
