//! Checks the map parser against real files. Read-only.
//!
//! ```text
//! map-check sectors <archive> [--dir map/europe]
//!     parse every .base sector; each walk must end exactly at the end of its file
//! map-check drive <game folder> <recording.cabrec> [--mod <archive>]... [--dir map/europe]
//!     how far the recorded truck positions are from road curves and prefab shapes
//!
//! map-check prefabs <game folder> [--mod <archive>]... [--dir map/europe]
//!     mount every archive of the game, read the prefab definitions and descriptors,
//!     and test where prefabs are placed against the nodes the map says they hang on
//!
//! map-check looks <game folder> [--mod <archive>]... [--dir map/europe]
//!     read the road look definitions and check that every road item's look is found
//!
//! map-check cities <game folder> [--mod <archive>]... [--dir map/europe]
//!     the city items of the map with their names, and how many have none
//!
//! map-check items <game folder> <Kind>... [--dir map/europe]
//!     layout diagnostic: tokens found at each offset of the bodies of those item kinds
//!
//! map-check spawns <game folder> [--mod <archive>]...
//!     layout diagnostic: the spawn point types of the prefab descriptors, by folder
//!
//! map-check curves <game folder> [--mod <archive>]...
//!     read the navigation curves of every prefab descriptor and check them against
//!     the nodes and against each other
//!
//! map-check route <graph.cabroute> <recording.cabrec>
//!     snap a recorded drive to a route graph and route from its start to its end
//!
//! map-check route-sim <graph.cabroute> [--mode best|shortest|small-roads] [--count N] [--seed S]
//!     [--save FILE] [--compare FILE]
//!     routes between random companies with fixed seed: found, length over the straight line,
//!     road driven twice, time, lights, highways; `--compare` against a saved run
//!
//! map-check companies <game folder> [--mod <archive>]... [--dir map/europe]
//!     what the nodes a company item lists are
//!
//! map-check bus-stops <game folder> [<x> <z>] [--mod <archive>]... [--dir map/europe]
//!     the coach stops of the map, by city; with a point, those around it
//!
//! map-check countries <game folder> [--mod <archive>]... [--dir map/europe]
//!     group the nodes of the map by the country id in their flags, against the country labels
//!
//! map-check near <game folder> <x> <z> [radius]
//!     the prefabs placed around a point, with names and descriptor paths
//! ```
//!
//! A mount here is every archive of the game folder, then the `--mod` files in
//! order. It proves no map identity; `map-build` mounts a profile's own mods.

mod bus_stops;
mod cities;
mod companies;
mod countries;
mod curves;
mod drive;
mod looks;
mod mounting;
mod near;
mod overlays;
mod prefabs;
mod route;
mod route_sim;
mod spawns;
mod world;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use mounting::Sources;
use scs_archive::{Archive, Limits};
use scs_map::{MapError, SUPPORTED_VERSION, Sector};

const USAGE: &str = "usage:
  map-check sectors <archive> [--dir map/europe]
  map-check drive   <game folder> <recording.cabrec> [--mod <archive>]... [--dir map/europe]
  map-check prefabs <game folder> [--mod <archive>]... [--dir map/europe]
  map-check looks   <game folder> [--mod <archive>]... [--dir map/europe]
  map-check cities  <game folder> [--mod <archive>]... [--dir map/europe]
  map-check near    <game folder> <x> <z> [radius, default 50]
  map-check clip-graph <graph.cabroute> <out.cabroute> <minx,minz,maxx,maxz>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("map-check: {message}");
            ExitCode::from(2)
        }
    }
}

/// Options that may appear anywhere: `--dir X` (default `map/europe`) and
/// `--mod FILE` (repeatable, mounted after the game's archives).
struct Options<'a> {
    dir: String,
    sources: Sources,
    rest: Vec<&'a String>,
}

fn split_options(args: &[String]) -> Options<'_> {
    let mut options = Options {
        dir: "map/europe".to_owned(),
        sources: Sources::default(),
        rest: Vec::new(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dir" => {
                if let Some(value) = iter.next() {
                    options.dir = value.clone();
                }
            }
            "--mod" => {
                if let Some(value) = iter.next() {
                    options.sources.mods.push(value.clone());
                }
            }
            _ => options.rest.push(arg),
        }
    }
    options
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let options = split_options(rest);
    match (command.as_str(), options.rest.as_slice()) {
        ("sectors", [archive]) => sectors(archive, &options.dir),
        ("drive", [game, recording]) => drive::run(game, &options.sources, recording, &options.dir),
        ("prefabs", [game]) => prefabs::run(game, &options.sources, &options.dir),
        ("looks", [game]) => looks::run(game, &options.sources, &options.dir),
        ("items", [game, kinds @ ..]) if !kinds.is_empty() => {
            overlays::run(game, &options.sources, &options.dir, kinds)
        }
        ("route", [graph, recording]) => route::run(graph, recording),
        ("route-cities", [graph, from, to]) => route::between(graph, from, to),
        ("clip-graph", [graph, out, bounds]) => route::clip(graph, out, bounds),
        ("route-components", [graph]) => route::components(graph),
        ("route-sim", _) => route_sim::run(&options.rest),
        ("route-random", [graph, count]) => {
            route::random(graph, count.parse().map_err(|_| "count must be a number")?)
        }
        ("curves", [game]) => curves::run(game, &options.sources, &options.dir),
        ("spawns", [game]) => spawns::run(game, &options.sources, &options.dir),
        ("cities", [game]) => cities::run(game, &options.sources, &options.dir),
        ("bus-stops", [game]) => bus_stops::run(game, &options.sources, &options.dir, None),
        ("bus-stops", [game, x, z]) => {
            let number = |text: &str| text.parse().map_err(|_| "x and z must be numbers");
            let around = [number(x)?, number(z)?];
            bus_stops::run(game, &options.sources, &options.dir, Some(around))
        }
        ("companies", [game]) => companies::run(game, &options.sources, &options.dir),
        ("countries", [game]) => countries::run(game, &options.sources, &options.dir),
        ("near", [game, x, z]) => near_args(game, &options, x, z, "50"),
        ("near", [game, x, z, radius]) => near_args(game, &options, x, z, radius),
        _ => Err(USAGE.into()),
    }
}

fn near_args(
    game: &str,
    options: &Options<'_>,
    x: &str,
    z: &str,
    radius: &str,
) -> Result<ExitCode, String> {
    let number = |name: &str, text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("{name} must be a number, got {text:?}"))
    };
    near::run(
        game,
        &options.sources,
        &options.dir,
        number("x", x)?,
        number("z", z)?,
        number("radius", radius)?,
    )
}

fn open(path: &str) -> Result<Box<dyn Archive>, String> {
    scs_archive::open(Path::new(path), Limits::default()).map_err(|e| format!("{path}: {e}"))
}

fn base_files(archive: &mut dyn Archive, dir: &str) -> Result<Vec<String>, String> {
    let listing = archive.list(dir).map_err(|e| format!("{dir}: {e}"))?;
    Ok(listing
        .files
        .into_iter()
        .filter(|f| f.ends_with(".base"))
        .map(|f| format!("{dir}/{f}"))
        .collect())
}

fn sectors(archive: &str, dir: &str) -> Result<ExitCode, String> {
    let mut archive = open(archive)?;
    let started = Instant::now();
    let files = base_files(archive.as_mut(), dir)?;
    let (mut parsed, mut bytes) = (0_usize, 0_usize);
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let (mut items, mut nodes) = (0_usize, 0_usize);
    let mut failures: Vec<(String, MapError)> = Vec::new();
    let mut versions: BTreeMap<i32, usize> = BTreeMap::new();
    // Which kinds each older version actually contains: a layout rule for a
    // kind that never appears in a real file of that version is not verified.
    let mut older: BTreeMap<i32, BTreeMap<String, usize>> = BTreeMap::new();
    let (mut min_norm, mut max_norm) = (f64::MAX, f64::MIN);
    for file in &files {
        let data = archive.read(file).map_err(|e| format!("{file}: {e}"))?;
        bytes += data.len();
        if data.len() >= 4 {
            let version = i32::from_le_bytes(data[..4].try_into().expect("4 bytes"));
            *versions.entry(version).or_default() += 1;
        }
        match Sector::parse(&data) {
            Ok(sector) => {
                parsed += 1;
                items += sector.items.len();
                nodes += sector.nodes.len();
                for item in &sector.items {
                    let kind = format!("{:?}", item.kind);
                    if sector.version != SUPPORTED_VERSION {
                        *older
                            .entry(sector.version)
                            .or_default()
                            .entry(kind.clone())
                            .or_default() += 1;
                    }
                    *kinds.entry(kind).or_default() += 1;
                }
                for node in &sector.nodes {
                    let norm = node
                        .rotation
                        .iter()
                        .map(|v| f64::from(*v).powi(2))
                        .sum::<f64>();
                    min_norm = min_norm.min(norm.sqrt());
                    max_norm = max_norm.max(norm.sqrt());
                }
            }
            Err(e) => failures.push((file.clone(), e)),
        }
    }
    println!(
        "sector files: {}  ({:.1} MB)",
        files.len(),
        bytes as f64 / 1e6
    );
    println!("versions: {versions:?}");
    println!("parsed: {parsed}   failed: {}", failures.len());
    println!("items: {items}   nodes: {nodes}");
    println!("items by kind: {kinds:?}");
    for (version, by_kind) in &older {
        println!("  version {version}: {by_kind:?}");
    }
    if nodes > 0 {
        println!(
            "node quaternion length: {min_norm:.6} .. {max_norm:.6} (1.0 means a unit quaternion)"
        );
    }
    println!("took {:.2} s", started.elapsed().as_secs_f64());
    for (file, error) in failures.iter().take(15) {
        println!("  FAILED {file}: {error}");
    }
    Ok(if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
