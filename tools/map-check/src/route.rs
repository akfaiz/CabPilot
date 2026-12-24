//! `map-check route <graph.cabroute> <recording.cabrec>`: does the route graph
//! match a real drive?
//!
//! Three things are measured. How many moving positions snap to a road that
//! points the way the truck is heading. How close that road is. And, for a
//! route from the start of the drive to its end, how much of the real drive
//! lies on the route.

use std::io::BufReader;
use std::process::ExitCode;
use std::time::Instant;

use map_route::{Guide, RouteGraph, Router, SnapOptions};

struct Sample {
    p: [f32; 2],
    heading: [f32; 2],
    /// The speed limit the game reports at this position, when it reports one.
    limit_mps: Option<f32>,
    /// The game's own route: meters and seconds left to the job's destination, when it has one.
    nav: Option<(f32, f32)>,
}

/// The moving positions of a recording, and the job's places in it (destination city and company,
/// source city and company; 0 for none) when it says them.
fn read_samples(recording: &str) -> Result<(Vec<Sample>, Option<[u64; 4]>), String> {
    let file = std::fs::File::open(recording).map_err(|e| format!("{recording}: {e}"))?;
    let reader = telemetry_replay::RecordingReader::new(BufReader::new(file))
        .map_err(|e| format!("{recording}: {e}"))?;
    let mut samples: Vec<Sample> = Vec::new();
    let mut job = None;
    for record in reader {
        let frame = record.map_err(|e| e.to_string())?.frame;
        if job.is_none() && frame.has(telemetry_ipc::frame::valid::JOB) && frame.job[1] != 0 {
            job = Some(frame.job);
        }
        if frame.speed_mps < 2.0 {
            continue; // stationary, or reversing: the heading says nothing about the road
        }
        let p = [frame.position_x as f32, frame.position_z as f32];
        if samples
            .last()
            .is_some_and(|l| (l.p[0] - p[0]).hypot(l.p[1] - p[1]) < 3.0)
        {
            continue;
        }
        let turns = f64::from(frame.heading_turns) * std::f64::consts::TAU;
        samples.push(Sample {
            p,
            heading: [(-turns.sin()) as f32, (-turns.cos()) as f32],
            limit_mps: (frame.nav_speed_limit_mps > 0.5).then_some(frame.nav_speed_limit_mps),
            nav: (frame.has(
                telemetry_ipc::frame::valid::NAV_DISTANCE | telemetry_ipc::frame::valid::NAV_TIME,
            ) && frame.nav_distance_m > 1.0)
                .then_some((frame.nav_distance_m, frame.nav_time_s)),
        });
    }
    Ok((samples, job))
}

pub fn run(graph_path: &str, recording: &str) -> Result<ExitCode, String> {
    let started = Instant::now();
    let bytes = std::fs::read(graph_path).map_err(|e| format!("{graph_path}: {e}"))?;
    let graph = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{graph_path}: {e}"))?;
    println!(
        "graph: {} vertices, {} edges, map {}, read in {:.1} s",
        graph.vertex_count(),
        graph.edge_count(),
        graph.source_map_id,
        started.elapsed().as_secs_f64()
    );
    let at = Instant::now();
    let router = Router::new(graph);
    println!("index built in {:.1} s", at.elapsed().as_secs_f64());
    let (samples, job) = read_samples(recording)?;
    println!("{} moving positions", samples.len());
    if samples.len() < 10 {
        return Err("too few positions".into());
    }

    let mut distances: Vec<f32> = Vec::new();
    let mut unmatched = 0_usize;
    for s in &samples {
        match router.snap(
            s.p,
            SnapOptions {
                radius_m: 25.0,
                heading: Some(s.heading),
            },
        ) {
            Some(snap) => distances.push(snap.distance_m),
            None => unmatched += 1,
        }
    }
    distances.sort_by(f32::total_cmp);
    if !distances.is_empty() {
        let pct = |q: f64| distances[((distances.len() - 1) as f64 * q).round() as usize];
        println!(
            "snapping with heading (25 m): {} matched, {unmatched} not; distance median {:.1} m, 90% {:.1} m, 99% {:.1} m",
            distances.len(),
            pct(0.5),
            pct(0.9),
            pct(0.99)
        );
    }

    speed_limits(&router, &samples);
    against_the_game(&router, &samples, job);

    // A route over the whole drive, then how much of the drive lies on it.
    let (first, last) = (&samples[0], &samples[samples.len() - 1]);
    let from = router
        .snap(
            first.p,
            SnapOptions {
                radius_m: 40.0,
                heading: Some(first.heading),
            },
        )
        .ok_or("the start of the drive is not near a road")?;
    let to = router.snap_all(last.p, 40.0, 2.0);
    if to.is_empty() {
        return Err("the end of the drive is not near a road".into());
    }
    let at = Instant::now();
    let route = router
        .route(from, &to, map_route::RouteMode::Best)
        .ok_or("no route from the start of the drive to its end")?;
    println!(
        "route start to end: {:.1} km, {:.0} min estimated, {} points, computed in {:.0} ms",
        route.length_m / 1000.0,
        route.time_s / 60.0,
        route.points.len(),
        at.elapsed().as_secs_f64() * 1000.0
    );
    let driven: f32 = samples
        .windows(2)
        .map(|w| (w[1].p[0] - w[0].p[0]).hypot(w[1].p[1] - w[0].p[1]))
        .sum();
    println!("driven: {:.1} km", driven / 1000.0);
    let mut guide = Guide::new(&route);
    let mut off: Vec<f32> = samples
        .iter()
        .map(|s| guide.locate(s.p).off_route_m)
        .collect();
    off.sort_by(f32::total_cmp);
    let within = |limit: f32| off.iter().filter(|d| **d <= limit).count() as f64 / off.len() as f64;
    println!(
        "the drive against the route: {:.1}% within 15 m, {:.1}% within 40 m, median {:.1} m, 90% {:.1} m",
        within(15.0) * 100.0,
        within(40.0) * 100.0,
        off[off.len() / 2],
        off[(off.len() as f64 * 0.9) as usize]
    );

    // Short legs: the route between two points of the drive about a kilometre
    // apart should be the road the driver took, give or take a junction.
    let (mut legs, mut same_road, mut detour_total, mut driven_total) = (0, 0, 0.0_f32, 0.0_f32);
    let mut worst: Vec<(f32, f32, f32, [f32; 2])> = Vec::new();
    let mut i = 0;
    while i + 1 < samples.len() {
        let mut j = i + 1;
        let mut leg = 0.0_f32;
        while j < samples.len() && leg < 1000.0 {
            leg += (samples[j].p[0] - samples[j - 1].p[0])
                .hypot(samples[j].p[1] - samples[j - 1].p[1]);
            j += 1;
        }
        if leg < 600.0 {
            break;
        }
        let (a, b) = (&samples[i], &samples[j - 1]);
        let from = router.snap(
            a.p,
            SnapOptions {
                radius_m: 30.0,
                heading: Some(a.heading),
            },
        );
        let to = router.snap_all(b.p, 30.0, 2.0);
        if let (Some(from), false) = (from, to.is_empty())
            && let Some(route) = router.route(from, &to, map_route::RouteMode::Best)
        {
            {
                legs += 1;
                let mut guide = Guide::new(&route);
                let on = samples[i..j]
                    .iter()
                    .filter(|s| guide.locate(s.p).off_route_m <= 20.0)
                    .count();
                if on as f32 >= 0.9 * (j - i) as f32 {
                    same_road += 1;
                } else if worst.len() < 5 {
                    worst.push((leg, route.length_m, on as f32 / (j - i) as f32, a.p));
                }
                detour_total += route.length_m;
                driven_total += leg;
            }
        }
        i = j - 1;
    }
    if legs > 0 {
        println!(
            "legs of about 1 km: {legs} routed, {same_road} follow the driven road (90% of positions within 20 m); routes {:.2} times the driven length in all",
            detour_total / driven_total
        );
        for (driven, route, share, at) in worst {
            println!(
                "  differs: driven {driven:.0} m, route {route:.0} m, {:.0}% on the route, starts at x {:.0} z {:.0}",
                share * 100.0,
                at[0],
                at[1]
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `map-check route-random <graph> <count>`: routes between random vertices,
/// to see how long a long route takes and how connected the graph is.
pub fn random(graph_path: &str, count: usize) -> Result<ExitCode, String> {
    let bytes = std::fs::read(graph_path).map_err(|e| format!("{graph_path}: {e}"))?;
    let graph = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{graph_path}: {e}"))?;
    let vertices = graph.vertex_count() as u64;
    let router = Router::new(graph);
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let (mut found, mut none) = (0, 0);
    let mut times: Vec<f64> = Vec::new();
    let mut lengths: Vec<f32> = Vec::new();
    for _ in 0..count {
        let (a, b) = (
            router.graph().vertex((next() % vertices) as u32),
            router.graph().vertex((next() % vertices) as u32),
        );
        let (Some(from), to) = (
            router.snap(a, SnapOptions::anywhere(10.0)),
            router.snap_all(b, 10.0, 2.0),
        ) else {
            continue;
        };
        if to.is_empty() {
            continue;
        }
        let at = Instant::now();
        let route = router.route(from, &to, map_route::RouteMode::Best);
        let ms = at.elapsed().as_secs_f64() * 1000.0;
        match route {
            Some(r) => {
                found += 1;
                times.push(ms);
                lengths.push(r.length_m);
            }
            None => none += 1,
        }
    }
    times.sort_by(f64::total_cmp);
    lengths.sort_by(f32::total_cmp);
    if !times.is_empty() {
        println!(
            "{found} routes found, {none} without a way; time median {:.0} ms, 90% {:.0} ms, slowest {:.0} ms; length median {:.0} km, longest {:.0} km",
            times[times.len() / 2],
            times[(times.len() as f64 * 0.9) as usize],
            times[times.len() - 1],
            lengths[lengths.len() / 2] / 1000.0,
            lengths[lengths.len() - 1] / 1000.0
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// The strongly connected components of the graph: the component of each
/// vertex, and the size of each component (iterative Tarjan).
pub fn strong_components(g: &RouteGraph) -> (Vec<u32>, Vec<usize>) {
    let n = g.vertex_count();
    const UNSEEN: u32 = u32::MAX;
    let mut index = vec![UNSEEN; n];
    let mut low = vec![0_u32; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut component = vec![UNSEEN; n];
    let mut sizes: Vec<usize> = Vec::new();
    let mut counter = 0_u32;
    for root in 0..n as u32 {
        if index[root as usize] != UNSEEN {
            continue;
        }
        let mut work: Vec<(u32, u32)> = vec![(root, g.edges_from(root).start)];
        index[root as usize] = counter;
        low[root as usize] = counter;
        counter += 1;
        stack.push(root);
        on_stack[root as usize] = true;
        while let Some(&mut (v, ref mut next)) = work.last_mut() {
            if *next < g.edges_from(v).end {
                let w = g.edge(*next).to;
                *next += 1;
                if index[w as usize] == UNSEEN {
                    index[w as usize] = counter;
                    low[w as usize] = counter;
                    counter += 1;
                    stack.push(w);
                    on_stack[w as usize] = true;
                    work.push((w, g.edges_from(w).start));
                } else if on_stack[w as usize] {
                    low[v as usize] = low[v as usize].min(index[w as usize]);
                }
            } else {
                work.pop();
                if let Some(&(parent, _)) = work.last() {
                    low[parent as usize] = low[parent as usize].min(low[v as usize]);
                }
                if low[v as usize] == index[v as usize] {
                    let id = sizes.len() as u32;
                    let mut size = 0;
                    while let Some(w) = stack.pop() {
                        on_stack[w as usize] = false;
                        component[w as usize] = id;
                        size += 1;
                        if w == v {
                            break;
                        }
                    }
                    sizes.push(size);
                }
            }
        }
    }
    (component, sizes)
}

/// `map-check route-components <graph>`: the strongly connected components of
/// the graph, largest first. A well-connected road network has one that holds
/// almost every vertex; the rest are islands, dead ends and mistakes.
pub fn components(graph_path: &str) -> Result<ExitCode, String> {
    let bytes = std::fs::read(graph_path).map_err(|e| format!("{graph_path}: {e}"))?;
    let g = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{graph_path}: {e}"))?;
    let n = g.vertex_count();
    let (component, sizes) = strong_components(&g);
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(sizes[c]));
    println!("{} components over {n} vertices", sizes.len());
    for &c in order.iter().take(8) {
        // Where its first vertex is, to tell the islands apart.
        let v = component.iter().position(|&x| x as usize == c).unwrap_or(0);
        let p = g.vertex(v as u32);
        println!(
            "  {:>8} vertices ({:.1}%), e.g. at x {:.0} z {:.0}",
            sizes[c],
            sizes[c] as f64 * 100.0 / n as f64,
            p[0],
            p[1]
        );
    }
    let mut indeg = vec![0_u32; n];
    for e in 0..g.edge_count() as u32 {
        indeg[g.edge(e).to as usize] += 1;
    }
    let (mut sinks, mut sources, mut through, mut unused) = (0, 0, 0, 0);
    for (v, &incoming) in indeg.iter().enumerate() {
        let outdeg = g.edges_from(v as u32).len();
        match (incoming > 0, outdeg > 0) {
            (true, false) => sinks += 1,
            (false, true) => sources += 1,
            (true, true) => through += 1,
            (false, false) => unused += 1,
        }
    }
    println!(
        "  vertices: {through} with traffic in and out, {sinks} sinks (in only), {sources} sources (out only), {unused} unused"
    );
    // Edges and road length by component: vertices alone overcount the dead
    // ends (a one-way road leaves its unused direction as a lone vertex).
    let mut edges = vec![0_usize; sizes.len()];
    let mut meters = vec![0.0_f64; sizes.len()];
    let (mut crossing, mut total_m) = (0_usize, 0.0_f64);
    for e in 0..g.edge_count() as u32 {
        let edge = g.edge(e);
        total_m += f64::from(edge.length_m);
        let (a, b) = (component[edge.from as usize], component[edge.to as usize]);
        if a == b {
            edges[a as usize] += 1;
            meters[a as usize] += f64::from(edge.length_m);
        } else {
            crossing += 1;
        }
    }
    println!(
        "  by edges and length ({crossing} edges join two components, which only happens in a one-way chain):"
    );
    for &c in order.iter().take(6) {
        println!(
            "  {:>8} edges ({:.1}%), {:.0} km of {:.0} km ({:.1}%)",
            edges[c],
            edges[c] as f64 * 100.0 / g.edge_count() as f64,
            meters[c] / 1000.0,
            total_m / 1000.0,
            meters[c] * 100.0 / total_m
        );
    }
    // Mid-sized fragments: not dead ends, yet cut off from the main network.
    let mut shown = 0;
    for &c in order.iter().skip(8) {
        if sizes[c] < 12 {
            break;
        }
        if shown < 12 && sizes[c] < 400 {
            let v = component.iter().position(|&x| x as usize == c).unwrap_or(0);
            let p = g.vertex(v as u32);
            println!(
                "  fragment of {} vertices, {} edges, at x {:.0} z {:.0}",
                sizes[c], edges[c], p[0], p[1]
            );
            shown += 1;
        }
    }
    let small = sizes.iter().filter(|&&s| s <= 4).count();
    println!("  {small} components of at most 4 vertices");
    Ok(ExitCode::SUCCESS)
}

/// `map-check clip-graph <graph> <out> <minx,minz,maxx,maxz>`: the part of a route graph inside a box of game meters,
/// written as a graph of its own for the same map. A small graph to keep as a test fixture.
pub fn clip(graph_path: &str, out_path: &str, bounds: &str) -> Result<ExitCode, String> {
    let numbers: Vec<f32> = bounds
        .split(',')
        .map(|n| {
            n.trim()
                .parse::<f32>()
                .map_err(|_| format!("{bounds}: not four numbers"))
        })
        .collect::<Result<_, _>>()?;
    let [min_x, min_z, max_x, max_z] = numbers[..] else {
        return Err(format!("{bounds}: expected minx,minz,maxx,maxz"));
    };
    if min_x >= max_x || min_z >= max_z {
        return Err("the box must have its minimum before its maximum".into());
    }
    let bytes = std::fs::read(graph_path).map_err(|e| format!("{graph_path}: {e}"))?;
    let graph = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{graph_path}: {e}"))?;
    let part = graph.clipped([min_x, min_z], [max_x, max_z]);
    let written = part.to_bytes();
    std::fs::write(out_path, &written).map_err(|e| format!("{out_path}: {e}"))?;
    println!(
        "{} of {} vertices, {} of {} edges, {} places, {} stops; {} bytes (from {})",
        part.vertex_count(),
        graph.vertex_count(),
        part.edge_count(),
        graph.edge_count(),
        part.places().len(),
        part.stops().len(),
        written.len(),
        bytes.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// `map-check route-cities <graph> <from> <to>`: the route between two cities by their game ids
/// (`barcelona napoli`), with its length and time and how much of it is a ferry or train line.
pub fn between(graph_path: &str, from: &str, to: &str) -> Result<ExitCode, String> {
    let bytes = std::fs::read(graph_path).map_err(|e| format!("{graph_path}: {e}"))?;
    let graph = RouteGraph::from_bytes(&bytes).map_err(|e| format!("{graph_path}: {e}"))?;
    let place = |name: &str| {
        let token = scs_map::string_to_token(name).ok_or(format!("{name}: not a game id"))?;
        graph
            .find_place(token, 0)
            .ok_or(format!("{name}: no such city on the map"))
    };
    let (a, b) = (place(from)?, place(to)?);
    let router = Router::new(graph);
    // A city's center can be on a road that leads nowhere: try the roads around both ends.
    let starts = router.snap_all(a, 1500.0, 1500.0);
    let ends = router.snap_all(b, 1500.0, 1500.0);
    let started = Instant::now();
    let mut best: Option<map_route::Route> = None;
    for start in starts.into_iter().take(60) {
        if let Some(route) = router.route(start, &ends, map_route::RouteMode::Best)
            && best.as_ref().is_none_or(|b| route.time_s < b.time_s)
        {
            best = Some(route);
        }
    }
    let Some(route) = best else {
        println!("{from} to {to}: no route");
        return Ok(ExitCode::from(1));
    };
    // A leg longer than 2 km between two neighbouring points is a ferry or train line.
    let mut crossing = 0.0_f32;
    for pair in route.points.windows(2) {
        let d = (pair[0][0] - pair[1][0]).hypot(pair[0][1] - pair[1][1]);
        if d > 2000.0 {
            crossing += d;
        }
    }
    println!(
        "{from} to {to}: {:.1} km, {:.0} min, of which {:.1} km on lines longer than 2 km a step; {} points, found in {} ms",
        route.length_m / 1000.0,
        route.time_s / 60.0,
        crossing / 1000.0,
        route.points.len(),
        started.elapsed().as_millis()
    );
    Ok(ExitCode::SUCCESS)
}

/// The speed the graph assumes on the road under each position against the
/// limit the game reports there: by the game's limit, how many
/// positions, and the median speed of the graph, in km/h. Only plain road
/// edges at full cost count (a penalty would lower the speed).
fn speed_limits(router: &Router, samples: &[Sample]) {
    // game limit (km/h, to 5) -> graph speeds in km/h
    let mut by_limit: std::collections::BTreeMap<i32, Vec<f32>> = std::collections::BTreeMap::new();
    let (mut within, mut counted) = (0_usize, 0_usize);
    for s in samples {
        let Some(limit) = s.limit_mps else { continue };
        let Some(snap) = router.snap(
            s.p,
            SnapOptions {
                radius_m: 25.0,
                heading: Some(s.heading),
            },
        ) else {
            continue;
        };
        let edge = router.graph().edge(snap.edge);
        if edge.kind != map_route::EdgeKind::Road || edge.cost_s <= 0.0 || edge.length_m < 5.0 {
            continue;
        }
        let model = edge.length_m / edge.cost_s * 3.6;
        let limit_kmh = limit * 3.6;
        by_limit
            .entry((limit_kmh / 5.0).round() as i32 * 5)
            .or_default()
            .push(model);
        counted += 1;
        if (model - limit_kmh).abs() <= 5.0 {
            within += 1;
        }
    }
    if counted == 0 {
        println!("speed limits: the recording has none on matched roads");
        return;
    }
    println!(
        "speed limits: {counted} positions on a road with a limit; the graph is within 5 km/h of the game's limit at {:.1}%",
        within as f64 * 100.0 / counted as f64
    );
    for (limit, mut model) in by_limit {
        model.sort_by(f32::total_cmp);
        println!(
            "  game limit {limit:>3} km/h: {:>5} positions, graph median {:.0} km/h (10% {:.0}, 90% {:.0})",
            model.len(),
            model[model.len() / 2],
            model[model.len() / 10],
            model[model.len() * 9 / 10]
        );
    }
}

/// The route to the job's destination from several points of the drive, against the game's own
/// distance and time left at those points: is the destination the game's, and are the
/// route and its time about the game's? One line per point: the game's meters and minutes, ours,
/// and our ratio to the game's.
fn against_the_game(router: &Router, samples: &[Sample], job: Option<[u64; 4]>) {
    let Some(job) = job else {
        let with_nav = samples.iter().filter(|s| s.nav.is_some()).count();
        println!(
            "the game's route: the recording does not say the job's destination ({with_nav} of {} positions have a game route distance)",
            samples.len()
        );
        return;
    };
    let Some(place) = router.graph().find_place(job[0], job[1]) else {
        println!("the game's route: the map has no place for the job's destination");
        return;
    };
    println!(
        "the game's route to the job's destination (x {:.0} z {:.0}), and ours from the same point:",
        place[0], place[1]
    );
    let to = router.snap_all(place, 150.0, 3.0);
    let with_nav: Vec<usize> = (0..samples.len())
        .filter(|i| samples[*i].nav.is_some())
        .collect();
    if with_nav.is_empty() || to.is_empty() {
        println!(
            "  nothing to compare: no game route in the recording, or no road at the destination"
        );
        return;
    }
    let mut ratios: Vec<f32> = Vec::new();
    for q in [0, 25, 50, 75, 95] {
        let i = with_nav[(with_nav.len() - 1) * q / 100];
        let s = &samples[i];
        let Some((game_m, game_s)) = s.nav else {
            continue;
        };
        let Some(from) = router.snap(
            s.p,
            SnapOptions {
                radius_m: 40.0,
                heading: Some(s.heading),
            },
        ) else {
            println!("  at {q}% of the drive: not on a road");
            continue;
        };
        let Some(route) = router.route(from, &to, map_route::RouteMode::Best) else {
            println!("  at {q}% of the drive: no route to the destination");
            continue;
        };
        let ratio = route.length_m / game_m;
        ratios.push(ratio);
        println!(
            "  at {q:>2}% of the drive: game {:.1} km {:.0} min; ours {:.1} km {:.0} min ({:.2} times the distance, {:.2} the time)",
            game_m / 1000.0,
            game_s / 60.0,
            route.length_m / 1000.0,
            route.time_s / 60.0,
            ratio,
            route.time_s / game_s.max(1.0)
        );
    }
    if !ratios.is_empty() {
        println!(
            "  our distance over the game's: {}",
            ratios
                .iter()
                .map(|r| format!("{r:.2}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}
