//! `map-check drive`: how far a recorded drive is from the map's roads, first
//! with road curves alone, then with the shapes of prefabs (junctions, ramps,
//! yards) added.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::token_to_string;

use crate::world::{
    Grid, Library, Point, Sectors, Segment, inside, place, point_segment, road_polyline, shape_of,
};

/// Roads and prefabs this far outside the recording's bounding box are left out.
const MARGIN: f64 = 1000.0;

struct Sample {
    p: Point,
    heading: Point,
}

pub fn run(game: &str, sources: &Sources, recording: &str, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;

    let samples = read_samples(recording)?;
    if samples.is_empty() {
        return Err("the recording has no moving positions".into());
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for s in &samples {
        for k in 0..2 {
            lo[k] = lo[k].min(s.p[k]);
            hi[k] = hi[k].max(s.p[k]);
        }
    }
    let near = |p: Point| (0..2).all(|k| p[k] >= lo[k] - MARGIN && p[k] <= hi[k] + MARGIN);
    let path_length: f64 = samples
        .windows(2)
        .map(|w| (w[1].p[0] - w[0].p[0]).hypot(w[1].p[1] - w[0].p[1]))
        .sum();
    println!(
        "recording: {} moving positions over about {:.1} km of driving, x {:.0}..{:.0}, z {:.0}..{:.0}",
        samples.len(),
        path_length / 1000.0,
        lo[0],
        hi[0],
        lo[1],
        hi[1]
    );

    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    println!(
        "{} sectors ({} skipped), {} nodes, {} roads, {} prefabs in the whole map; {} prefab descriptors",
        sectors.parsed,
        sectors.skipped,
        sectors.nodes.len(),
        sectors.roads.len(),
        sectors.prefabs.len(),
        library.descriptors.len()
    );

    // Geometry near the drive, kept by kind so each can be added in turn.
    let mut roads: Vec<Segment> = Vec::new();
    let mut grid_items = Grid::new(50.0);
    let mut grid_prefab_tagged = Grid::new(50.0);
    let mut hidden_road_segments: Vec<Segment> = Vec::new();
    let (mut road_count, mut hidden_roads, mut roads_missing_node) = (0_usize, 0_usize, 0_usize);
    for (road, hidden, pos) in &sectors.roads {
        if !near([f64::from(pos[0]), f64::from(pos[2])]) {
            continue;
        }
        let Some(line) = road_polyline(&sectors.nodes, road) else {
            roads_missing_node += 1;
            continue;
        };
        let target = if *hidden {
            hidden_roads += 1;
            &mut hidden_road_segments
        } else {
            road_count += 1;
            &mut roads
        };
        target.extend(line.windows(2).map(|w| (w[0], w[1])));
        if !*hidden {
            for w in line.windows(2) {
                grid_items.insert_tagged(w[0], w[1], road.look);
            }
        }
    }
    let (mut prefab_roads, mut prefab_control): (Vec<Segment>, Vec<Segment>) = (vec![], vec![]);
    let (mut hidden_prefab_roads, mut hidden_prefab_control): (Vec<Segment>, Vec<Segment>) =
        (vec![], vec![]);
    // (outline, color flags, token of the prefab that owns it)
    let mut areas: Vec<(Vec<Point>, u8, u64)> = Vec::new();
    // (descriptor path, closest the drive came to this prefab's links), visible prefabs only
    let mut passed: Vec<(String, f64)> = Vec::new();
    let (mut prefab_count, mut hidden_prefabs, mut unplaced, mut with_roads) =
        (0_usize, 0_usize, 0_usize, 0_usize);
    for item in &sectors.prefabs {
        if !near([f64::from(item.position[0]), f64::from(item.position[2])]) {
            continue;
        }
        let placed = library
            .descriptors
            .get(&item.token)
            .and_then(|d| Some((d, sectors.nodes_of(item, d)?)))
            .and_then(|(d, world)| Some((d, place(d, &world, item.origin)?)));
        let Some((descriptor, placement)) = placed else {
            unplaced += 1;
            continue;
        };
        let shape = shape_of(descriptor, &placement);
        if item.hidden {
            hidden_prefabs += 1;
            hidden_prefab_roads.extend(shape.roads);
            hidden_prefab_control.extend(shape.control);
        } else {
            prefab_count += 1;
            if !shape.roads.is_empty() {
                with_roads += 1;
            }
            let mut closest = f64::MAX;
            for (a, b) in shape.roads.iter().chain(&shape.control) {
                grid_prefab_tagged.insert_tagged(*a, *b, item.token);
                for s in &samples {
                    closest = closest.min(point_segment(s.p, *a, *b));
                }
            }
            if closest < f64::MAX {
                let path = library
                    .defs
                    .get(&item.token)
                    .map_or_else(|| "?".to_owned(), |d| d.descriptor.clone());
                passed.push((path, closest));
            }
            prefab_roads.extend(shape.roads);
            prefab_control.extend(shape.control);
        }
        areas.extend(shape.areas.into_iter().map(|(r, c)| (r, c, item.token)));
    }
    println!(
        "near the drive: {road_count} visible roads (+{hidden_roads} hidden, {roads_missing_node} with a missing node), {prefab_count} visible prefabs (+{hidden_prefabs} hidden, {unplaced} could not be placed), of the visible prefabs {with_roads} have road links; {} road segments, {} prefab road segments, {} prefab control links, {} area outlines",
        roads.len(),
        prefab_roads.len(),
        prefab_control.len(),
        areas.len()
    );

    let mut grid_roads = Grid::new(50.0);
    grid_roads.extend(&roads);
    let mut grid_prefabs = Grid::new(50.0);
    grid_prefabs.extend(&roads);
    grid_prefabs.extend(&prefab_roads);
    let mut grid_control = Grid::new(50.0);
    grid_control.extend(&roads);
    grid_control.extend(&prefab_roads);
    grid_control.extend(&prefab_control);
    let mut grid_hidden = Grid::new(50.0);
    grid_hidden.extend(&roads);
    grid_hidden.extend(&prefab_roads);
    grid_hidden.extend(&prefab_control);
    grid_hidden.extend(&hidden_road_segments);
    grid_hidden.extend(&hidden_prefab_roads);
    grid_hidden.extend(&hidden_prefab_control);

    let configs = [
        ("road curves only", &grid_roads),
        ("roads + prefab roads", &grid_prefabs),
        ("roads + prefab roads + prefab control links", &grid_control),
        (
            "all of the above + hidden roads and hidden prefabs",
            &grid_hidden,
        ),
    ];
    let mut main_results = Vec::new();
    for (label, grid) in configs {
        let results: Vec<Option<(f64, Point)>> =
            samples.iter().map(|s| grid.nearest(s.p, 200.0)).collect();
        distribution(label, &results);
        if label == "roads + prefab roads" {
            main_results = results;
        }
    }

    // Heading and the leftovers, for the main configuration.
    let (mut compared, mut parallel) = (0_usize, 0_usize);
    for (s, r) in samples.iter().zip(&main_results) {
        if let Some((_, dir)) = r.filter(|(d, _)| *d < 15.0) {
            compared += 1;
            if (s.heading[0] * dir[0] + s.heading[1] * dir[1]).abs() > 0.9 {
                parallel += 1;
            }
        }
    }
    if compared > 0 {
        println!(
            "heading follows the nearest road or prefab road (|cos| > 0.9, within 15 m): {:.1} %  ({parallel} of {compared})",
            100.0 * parallel as f64 / compared as f64
        );
    }

    passed_prefabs(&passed);
    lanes(&samples, &grid_items, &library);
    attribution(&samples, &grid_items, &grid_prefab_tagged, &library);

    let far: Vec<usize> = main_results
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_none_or(|(d, _)| d > 10.0))
        .map(|(i, _)| i)
        .collect();
    println!(
        "positions over 10 m from every road and prefab road: {}",
        far.len()
    );
    if !far.is_empty() {
        // Which area outlines hold the far positions, and what are they?
        let mut by_color: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_prefab: BTreeMap<String, usize> = BTreeMap::new();
        let mut in_area = 0_usize;
        for i in &far {
            let hit = areas
                .iter()
                .find(|(ring, _, _)| inside(ring, samples[*i].p));
            if let Some((_, color, token)) = hit {
                in_area += 1;
                *by_color.entry(color_name(*color)).or_default() += 1;
                let name = library
                    .defs
                    .get(token)
                    .map_or_else(|| "?".to_owned(), |d| d.descriptor.clone());
                *by_prefab.entry(name).or_default() += 1;
            }
        }
        println!(
            "  inside a prefab area outline: {in_area} of {} (first outline that holds the point)",
            far.len()
        );
        println!("  by outline color: {by_color:?}");
        let mut top: Vec<_> = by_prefab.into_iter().collect();
        top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (name, n) in top.iter().take(6) {
            println!("    {n:>4}  {name}");
        }
        println!("  where in the drive (sample numbers): {}", runs(&far));
        for i in far.iter().take(12) {
            let p = samples[*i].p;
            let road = grid_items.nearest_hit(p, 60.0);
            let prefab = grid_prefab_tagged.nearest_hit(p, 60.0);
            println!(
                "    sample {i}: {:.1} m from the nearest line; nearest road item {}, nearest prefab link {}",
                main_results[*i].map_or(f64::NAN, |(d, _)| d),
                road.map_or_else(
                    || "none within 60 m".to_owned(),
                    |h| format!("{:.1} m ({})", h.distance, look_label(&library, h.tag))
                ),
                prefab.map_or_else(
                    || "none within 60 m".to_owned(),
                    |h| format!("{:.1} m ({})", h.distance, prefab_category(&library, h.tag))
                ),
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The outline color the in-game map uses, from the prefab's color flags.
fn color_name(flags: u8) -> String {
    let base = if flags & 0b0010 != 0 {
        "light"
    } else if flags & 0b0100 != 0 {
        "dark"
    } else if flags & 0b1000 != 0 {
        "green"
    } else {
        "other"
    };
    if flags & 1 != 0 {
        format!("{base}, drawn over roads")
    } else {
        base.to_owned()
    }
}

fn read_samples(recording: &str) -> Result<Vec<Sample>, String> {
    let file = std::fs::File::open(recording).map_err(|e| format!("{recording}: {e}"))?;
    let reader = telemetry_replay::RecordingReader::new(BufReader::new(file))
        .map_err(|e| format!("{recording}: {e}"))?;
    let mut samples: Vec<Sample> = Vec::new();
    for record in reader {
        let frame = record.map_err(|e| e.to_string())?.frame;
        if frame.speed_mps.abs() < 1.0 {
            continue; // stationary: adds nothing but duplicates
        }
        let p = [frame.position_x, frame.position_z];
        if samples
            .last()
            .is_some_and(|l| (l.p[0] - p[0]).hypot(l.p[1] - p[1]) < 1.0)
        {
            continue;
        }
        let turns = f64::from(frame.heading_turns) * std::f64::consts::TAU;
        samples.push(Sample {
            p,
            heading: [-turns.sin(), -turns.cos()],
        });
    }
    Ok(samples)
}

fn distribution(label: &str, results: &[Option<(f64, Point)>]) {
    let mut d: Vec<f64> = results.iter().filter_map(|r| r.map(|(d, _)| d)).collect();
    let none = results.len() - d.len();
    d.sort_by(f64::total_cmp);
    let n = d.len();
    println!("{label}:");
    if n == 0 {
        println!("  no position had a road within 200 m");
        return;
    }
    let pct = |q: f64| d[((n - 1) as f64 * q).round() as usize];
    println!(
        "  nearest: median {:.2} m, 90% {:.2} m, 99% {:.2} m, max {:.2} m   ({none} with nothing within 200 m)",
        pct(0.5),
        pct(0.9),
        pct(0.99),
        d[n - 1]
    );
    let total = results.len() as f64;
    let share = |limit: f64| 100.0 * d.iter().filter(|v| **v <= limit).count() as f64 / total;
    println!(
        "  within 3 m {:.1} %   5 m {:.1} %   10 m {:.1} %   20 m {:.1} %   (of {})",
        share(3.0),
        share(5.0),
        share(10.0),
        share(20.0),
        results.len()
    );
}

/// "0..95, 120, 300..305": consecutive numbers collapsed.
fn runs(indices: &[usize]) -> String {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < indices.len() {
        let mut j = i;
        while j + 1 < indices.len() && indices[j + 1] == indices[j] + 1 {
            j += 1;
        }
        parts.push(if i == j {
            indices[i].to_string()
        } else {
            format!("{}..{}", indices[i], indices[j])
        });
        i = j + 1;
    }
    if parts.len() > 14 {
        let rest = parts.len() - 14;
        parts.truncate(14);
        parts.push(format!("and {rest} more runs"));
    }
    parts.join(", ")
}

/// Where the truck sits across the road, by road look. Only positions within
/// 10 m of a road item's curve whose heading is within about 25 degrees of
/// the road's direction (either way) are used, so a truck crossing or
/// turning does not count as a lane position.
fn lanes(samples: &[Sample], grid: &Grid, library: &Library) {
    // look token -> offsets to the right of the truck's own travel direction
    let mut by_look: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
    // look token -> side of the road item's own centre line, by whether the
    // truck travels with or against the item's direction
    let mut with_dir: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
    let mut against_dir: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
    let mut used = 0_usize;
    for s in samples {
        let Some(hit) = grid.nearest_hit(s.p, 10.0) else {
            continue;
        };
        let along = s.heading[0] * hit.direction[0] + s.heading[1] * hit.direction[1];
        if along.abs() < 0.9 {
            continue;
        }
        used += 1;
        // The truck's right is the road's right when it travels with the road.
        let right_of_travel = if along > 0.0 { hit.right } else { -hit.right };
        by_look.entry(hit.tag).or_default().push(right_of_travel);
        let side = if along > 0.0 {
            &mut with_dir
        } else {
            &mut against_dir
        };
        side.entry(hit.tag).or_default().push(hit.right);
    }
    println!(
        "lane position: {used} of {} positions are within 10 m of a road and along it",
        samples.len()
    );
    println!(
        "  (meters to the right of the road's centre line, in the truck's direction of travel; right-hand traffic)"
    );
    let mut rows: Vec<_> = by_look.into_iter().collect();
    rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    let median_side = |m: &BTreeMap<u64, Vec<f64>>, token: u64| -> String {
        m.get(&token).map_or_else(
            || "none".to_owned(),
            |v| {
                let mut v = v.clone();
                v.sort_by(f64::total_cmp);
                format!("{} at {:+.2} m", v.len(), v[(v.len() - 1) / 2])
            },
        )
    };
    for (token, mut v) in rows {
        let (with_text, against_text) = (
            median_side(&with_dir, token),
            median_side(&against_dir, token),
        );
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        let (name, layout, size) = library.looks.get(&token).map_or_else(
            || (token_to_string(token), "?".to_owned(), "?".to_owned()),
            |l| {
                (
                    format!("{} {:?}", l.name, l.title.as_deref().unwrap_or("")),
                    crate::looks::layout(l),
                    l.size_right.map_or_else(
                        || "no road_size".to_owned(),
                        |s| format!("road_size_right {s}"),
                    ),
                )
            },
        );
        println!(
            "  {:>4} positions, lanes {layout}, {size}: median {:+.2} m, quartiles {:+.2} .. {:+.2} m, 10th..90th percentile {:+.2} .. {:+.2} m   [{name}]",
            v.len(),
            at(0.5),
            at(0.25),
            at(0.75),
            at(0.1),
            at(0.9)
        );
        println!(
            "        side of the road item's own centre line: travelling with its direction {with_text}; against it {against_text}"
        );
    }
}

/// Which prefabs the drive went through: how many came within 10 m, by kind,
/// and how close the drive came to the nearest of each kind.
fn passed_prefabs(passed: &[(String, f64)]) {
    let mut by_kind: BTreeMap<String, (usize, usize, f64)> = BTreeMap::new();
    for (path, closest) in passed {
        let e = by_kind
            .entry(descriptor_kind(path))
            .or_insert((0, 0, f64::MAX));
        e.0 += 1;
        if *closest <= 10.0 {
            e.1 += 1;
        }
        e.2 = e.2.min(*closest);
    }
    println!("prefabs near the drive, by kind (visible prefabs with links):");
    for (kind, (all, within, closest)) in by_kind {
        println!(
            "  {kind:<28} {all:>4} placed nearby, {within:>3} passed within 10 m, closest approach {closest:.1} m"
        );
    }
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for (path, closest) in passed {
        if *closest <= 10.0 {
            *names.entry(path.as_str()).or_default() += 1;
        }
    }
    let mut top: Vec<_> = names.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (path, n) in top.iter().take(8) {
        println!("    {n:>3} x {path}");
    }
}

/// "ger7 \"ger road 2 city narrow tmpl\"" for a look token.
fn look_label(library: &Library, token: u64) -> String {
    library.looks.get(&token).map_or_else(
        || token_to_string(token),
        |l| format!("{} {:?}", l.name, l.title.as_deref().unwrap_or("")),
    )
}

/// The folder a prefab's descriptor lives in, two levels deep:
/// `prefab2/round_temp` for a roundabout.
fn prefab_category(library: &Library, token: u64) -> String {
    library
        .defs
        .get(&token)
        .map_or_else(|| "?".to_owned(), |d| descriptor_kind(&d.descriptor))
}

/// The first two folders of a descriptor path (`prefab2/cross_temp`), with
/// `(roundabout)` added when the file name says so. The folder alone hides
/// roundabouts: they sit among the crossroads.
fn descriptor_kind(path: &str) -> String {
    let base = path.split('/').take(2).collect::<Vec<_>>().join("/");
    let round = scs_map::descriptor_is_roundabout(path);
    if round {
        format!("{base} (roundabout)")
    } else {
        base
    }
}

/// For every position: is the nearest line a road item or a prefab link, and
/// if a prefab, of which kind? How close, by kind.
fn attribution(samples: &[Sample], roads: &Grid, prefabs: &Grid, library: &Library) {
    let mut by_kind: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for s in samples {
        let road = roads.nearest_hit(s.p, 200.0);
        let prefab = prefabs.nearest_hit(s.p, 200.0);
        let (kind, d) = match (road, prefab) {
            (Some(r), Some(p)) if p.distance < r.distance => {
                (prefab_category(library, p.tag), p.distance)
            }
            (Some(r), _) => ("road item".to_owned(), r.distance),
            (None, Some(p)) => (prefab_category(library, p.tag), p.distance),
            (None, None) => continue,
        };
        by_kind.entry(kind).or_default().push(d);
    }
    println!("what the nearest line is, and how far (all positions):");
    let mut rows: Vec<_> = by_kind.into_iter().collect();
    rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    for (kind, mut v) in rows {
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        println!(
            "  {:>5} positions nearest to {kind:<28} median {:.2} m, 90% {:.2} m, max {:.2} m",
            v.len(),
            at(0.5),
            at(0.9),
            v[v.len() - 1]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_numbers_are_collapsed() {
        assert_eq!(runs(&[]), "");
        assert_eq!(runs(&[4]), "4");
        assert_eq!(runs(&[0, 1, 2, 9, 11, 12]), "0..2, 9, 11..12");
    }

    #[test]
    fn roundabouts_are_told_apart_by_file_name_not_by_folder() {
        let kind = descriptor_kind;
        assert_eq!(
            kind("prefab2/cross_temp/at/at_r1_x_r1_sw_round_narrow_tmpl.ppd"),
            "prefab2/cross_temp (roundabout)"
        );
        assert_eq!(
            kind("prefab2/cross_temp/ger/ger_roundabout_2.ppd"),
            "prefab2/cross_temp (roundabout)"
        );
        assert_eq!(
            kind("prefab2/cross_temp/at/at_cross_1.ppd"),
            "prefab2/cross_temp"
        );
        // "round" inside another word is not a roundabout.
        assert_eq!(kind("prefab2/depot/underground_park.ppd"), "prefab2/depot");
        assert_eq!(kind("prefab2/depot/ground_1.ppd"), "prefab2/depot");
        assert_eq!(kind("prefab2/fork_temp/x_around.ppd"), "prefab2/fork_temp");
        assert_eq!(kind("garage"), "garage");
    }

    #[test]
    fn long_lists_are_cut_short() {
        let many: Vec<usize> = (0..40).map(|i| i * 2).collect();
        let text = runs(&many);
        assert!(text.ends_with("and 26 more runs"), "{text}");
    }

    #[test]
    fn color_flags_name_the_outline() {
        assert_eq!(color_name(0b0010), "light");
        assert_eq!(color_name(0b0100), "dark");
        assert_eq!(color_name(0b1000), "green");
        assert_eq!(color_name(0b0000), "other");
        assert_eq!(color_name(0b0011), "light, drawn over roads");
    }
}
