//! `map-check prefabs`: do prefab descriptors load, and does placing a prefab
//! by one node put its other nodes where the map says they are?
//!
//! The map names, for every prefab item, the world nodes it hangs on. The
//! descriptor gives the same connection points in the prefab's own
//! coordinates. Pin one to its world node, turn the prefab to face it, and the
//! others must land on their world nodes. Which descriptor node pairs with
//! which world node, and whether the facing is the same or opposite, are not
//! documented, so each combination is tried and the data decides.

use std::collections::BTreeMap;
use std::process::ExitCode;
use std::time::Instant;

use crate::mounting::{self, Sources};
use scs_map::{Node, Placement, PrefabDescriptor, token_to_string};

use crate::world::{Library, Sectors};

/// How the descriptor's nodes pair with the item's node list.
#[derive(Clone, Copy, Debug)]
enum Pairing {
    /// item node `i` is descriptor node `i`
    Direct,
    /// item node `i` is descriptor node `(origin + i) mod n`
    FromOrigin,
}

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let started = Instant::now();
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;

    let lib = Library::load(&mut vfs)?;
    println!(
        "definitions: {} in {} files, {} distinct tokens, {} tokens defined again with another descriptor (first kept)",
        lib.def_total,
        lib.def_files,
        lib.defs.len(),
        lib.conflicts
    );
    println!(
        "descriptors: {} parsed, {} not in any archive, {} failed; versions {:?}",
        lib.descriptors.len(),
        lib.missing,
        lib.failed,
        lib.versions
    );
    for s in &lib.samples {
        println!("  {s}");
    }

    // How much road shape the descriptors hold at all.
    let (mut with_roads, mut control_only, mut areas_only, mut empty) =
        (0_usize, 0_usize, 0_usize, 0_usize);
    for d in lib.descriptors.values() {
        let links = d.road_links();
        let (mut roads, mut control) = (0_usize, 0_usize);
        for (i, j) in &links {
            if d.is_control_link(*i, *j) {
                control += 1;
            } else {
                roads += 1;
            }
        }
        if roads > 0 {
            with_roads += 1;
        } else if control > 0 {
            control_only += 1;
        } else if d.map_points.iter().any(|p| p.neighbours.len() > 1) {
            areas_only += 1;
        } else {
            empty += 1;
        }
    }
    println!(
        "descriptor shapes: {with_roads} have road links, {control_only} only control links, {areas_only} only area outlines, {empty} nothing drawn"
    );

    let sectors = Sectors::load(&mut vfs, dir)?;
    println!(
        "sectors: {} parsed, {} skipped; {} nodes; {} prefab items",
        sectors.parsed,
        sectors.skipped,
        sectors.nodes.len(),
        sectors.prefabs.len()
    );

    let mut unresolved: BTreeMap<u64, usize> = BTreeMap::new();
    let mut no_descriptor: BTreeMap<u64, usize> = BTreeMap::new();
    let mut origins: BTreeMap<u8, usize> = BTreeMap::new();
    let (mut usable, mut count_differs, mut node_unknown, mut single) =
        (0_usize, 0_usize, 0_usize, 0_usize);
    let combos = [
        (Pairing::Direct, false),
        (Pairing::Direct, true),
        (Pairing::FromOrigin, false),
        (Pairing::FromOrigin, true),
    ];
    let mut errors: Vec<Vec<f64>> = vec![Vec::new(); combos.len()];
    for item in &sectors.prefabs {
        *origins.entry(item.origin).or_default() += 1;
        if !lib.defs.contains_key(&item.token) {
            *unresolved.entry(item.token).or_default() += 1;
            continue;
        }
        let Some(descriptor) = lib.descriptors.get(&item.token) else {
            *no_descriptor.entry(item.token).or_default() += 1;
            continue;
        };
        if item.nodes.len() != descriptor.nodes.len() {
            count_differs += 1;
            continue;
        }
        let Some(world_nodes) = sectors.nodes_of(item, descriptor) else {
            node_unknown += 1;
            continue;
        };
        if world_nodes.len() < 2 {
            single += 1;
            continue;
        }
        usable += 1;
        for (slot, (pairing, reversed)) in combos.iter().enumerate() {
            errors[slot].push(placement_error(
                descriptor,
                &world_nodes,
                *pairing,
                item.origin,
                *reversed,
            ));
        }
    }
    println!(
        "prefab items: {} total; {} have no definition ({} distinct tokens); {} have a definition but no descriptor ({} tokens); {count_differs} list a different number of nodes than the descriptor; {node_unknown} name a node not in the sectors read; {single} have under 2 nodes; {usable} can be tested",
        sectors.prefabs.len(),
        unresolved.values().sum::<usize>(),
        unresolved.len(),
        no_descriptor.values().sum::<usize>(),
        no_descriptor.len(),
    );
    for (token, n) in unresolved.iter().take(5) {
        println!("  no definition: {} ({n} items)", token_to_string(*token));
    }
    for (token, n) in no_descriptor.iter().take(5) {
        println!("  no descriptor: {} ({n} items)", token_to_string(*token));
    }
    println!("origin byte values: {origins:?}");

    println!(
        "placement test (largest distance of any node from where the map puts it), {usable} prefabs:"
    );
    for (slot, (pairing, reversed)) in combos.iter().enumerate() {
        let mut e = std::mem::take(&mut errors[slot]);
        e.sort_by(f64::total_cmp);
        let within = |limit: f64| e.iter().filter(|v| **v <= limit).count();
        let share = |n: usize| 100.0 * n as f64 / e.len().max(1) as f64;
        println!(
            "  {:<10} reversed={:<5}  within 0.5 m: {:>5.1}%   within 2 m: {:>5.1}%   median {:>8.3} m   90th pct {:>9.3} m   worst {:>9.3} m",
            format!("{pairing:?}"),
            reversed,
            share(within(0.5)),
            share(within(2.0)),
            percentile(&e, 0.5),
            percentile(&e, 0.9),
            e.last().copied().unwrap_or(f64::NAN),
        );
    }
    println!("took {:.2} s", started.elapsed().as_secs_f64());
    Ok(ExitCode::SUCCESS)
}

/// The largest distance, over all nodes but the pinned one, between where the
/// placed descriptor puts a node and where the map has it.
fn placement_error(
    descriptor: &PrefabDescriptor,
    world: &[Node],
    pairing: Pairing,
    origin: u8,
    reversed: bool,
) -> f64 {
    let n = descriptor.nodes.len();
    let index = |i: usize| match pairing {
        Pairing::Direct => i,
        Pairing::FromOrigin => (usize::from(origin) + i) % n,
    };
    let placement = Placement::pin(&descriptor.nodes[index(0)], &world[0], reversed);
    (1..n)
        .map(|i| {
            let at = placement.apply(descriptor.nodes[index(i)].position);
            (at[0] - world[i].position[0]).hypot(at[1] - world[i].position[2])
        })
        .fold(0.0, f64::max)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let at = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[at]
}
