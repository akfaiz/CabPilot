//! `map-check companies`: what the nodes a company item lists are.
//! For each marker the item gives its nodes (0xF1, 0xF2, 0xF3, 0xF5): are they
//! nodes of the map, how far from the company's position, and does a prefab
//! hang on them? And the prefab the item names, the yard of the company: is it
//! on the map, has it lanes, and where are its gates?

use std::collections::{BTreeMap, HashMap};
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_world::{Library, Sectors};

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    // node uid -> the prefabs that use it
    let mut prefab_of: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, p) in sectors.prefabs.iter().enumerate() {
        for n in &p.nodes {
            prefab_of.entry(*n).or_default().push(i);
        }
    }
    // marker -> (nodes, found, in a prefab, distances)
    let mut by_marker: BTreeMap<u32, (usize, usize, usize, Vec<f64>)> = BTreeMap::new();
    let mut company_in_prefab = 0_usize;
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for c in &sectors.companies {
        *sizes.entry(c.nodes.len()).or_default() += 1;
        let mut any_prefab = false;
        for (uid, marker) in &c.nodes {
            let e = by_marker.entry(*marker).or_default();
            e.0 += 1;
            if let Some(node) = sectors.nodes.get(uid) {
                e.1 += 1;
                e.3.push(
                    (node.position[0] - f64::from(c.position[0]))
                        .hypot(node.position[2] - f64::from(c.position[2])),
                );
            }
            if prefab_of.contains_key(uid) {
                e.2 += 1;
                any_prefab = true;
            }
        }
        company_in_prefab += usize::from(any_prefab);
    }
    println!(
        "{} companies; {company_in_prefab} have a listed node that a prefab uses",
        sectors.companies.len()
    );
    println!(
        "nodes listed per company: {}",
        sizes
            .iter()
            .map(|(n, c)| format!("{n}: {c}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (marker, (nodes, found, in_prefab, mut dist)) in by_marker {
        dist.sort_by(f64::total_cmp);
        let at = |q: usize| dist.get(dist.len() * q / 100).copied().unwrap_or(f64::NAN);
        println!(
            "  marker {marker:#04x}: {nodes} nodes, {found} on the map, {in_prefab} used by a prefab; distance to the company: median {:.0} m, 90% {:.0} m",
            at(50),
            at(90)
        );
    }
    yards(&sectors, &library, &prefab_of);
    Ok(ExitCode::SUCCESS)
}

/// The prefab each company item names: is it on the map, and where do roads or other prefabs meet it (its gates)?
fn yards(sectors: &Sectors, library: &Library, prefab_of: &HashMap<u64, Vec<usize>>) {
    let by_uid: HashMap<u64, usize> = (sectors.prefabs.iter().enumerate())
        .map(|(i, p)| (p.uid, i))
        .collect();
    let mut road_nodes: HashMap<u64, usize> = HashMap::new();
    for (road, ..) in &sectors.roads {
        for n in [road.start_node, road.end_node] {
            *road_nodes.entry(n).or_default() += 1;
        }
    }
    let (mut found, mut with_lanes) = (0_usize, 0_usize);
    let mut gates_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut to_gate: Vec<f64> = Vec::new();
    for c in &sectors.companies {
        let Some(&i) = by_uid.get(&c.prefab) else {
            continue;
        };
        found += 1;
        let prefab = &sectors.prefabs[i];
        let lanes = library
            .descriptors
            .get(&prefab.token)
            .is_some_and(|d| !d.curves.is_empty());
        with_lanes += usize::from(lanes);
        let gates: Vec<f64> = (prefab.nodes.iter())
            .filter(|n| {
                road_nodes.contains_key(n)
                    || prefab_of
                        .get(n)
                        .is_some_and(|users| users.iter().any(|&u| u != i))
            })
            .filter_map(|n| sectors.nodes.get(n))
            .map(|n| {
                (n.position[0] - f64::from(c.position[0]))
                    .hypot(n.position[2] - f64::from(c.position[2]))
            })
            .collect();
        *gates_of.entry(gates.len()).or_default() += 1;
        to_gate.extend(gates.iter().copied().min_by(f64::total_cmp));
    }
    to_gate.sort_by(f64::total_cmp);
    let at = |q: usize| {
        to_gate
            .get(to_gate.len() * q / 100)
            .copied()
            .unwrap_or(f64::NAN)
    };
    println!(
        "{found} of {} companies name a prefab on the map, {with_lanes} of them one with lanes",
        sectors.companies.len()
    );
    println!(
        "  gates per yard: {gates_of:?}; nearest gate to the company: median {:.0} m, 90% {:.0} m, 99% {:.0} m",
        at(50),
        at(90),
        at(99)
    );
}
