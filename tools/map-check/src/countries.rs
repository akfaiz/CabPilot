//! `map-check countries`: does the country id in the flags of a node say which
//! country the node lies in? Groups the nodes of the map by that id
//! and sets the middle of each group beside the country's label position from
//! `def/country`.

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_world::{Library, Sectors};

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    println!(
        "{} country definitions; {} nodes on the map",
        library.countries.len(),
        sectors.nodes.len()
    );
    // id -> (nodes, sum x, sum z)
    let mut groups: BTreeMap<u32, (usize, f64, f64)> = BTreeMap::new();
    // id -> how many of its nodes lie nearest to the label of the country with that id, and
    // which other country's label most of the others lie nearest to.
    let mut nearest_own: BTreeMap<u32, usize> = BTreeMap::new();
    let mut nearest_other: BTreeMap<u32, BTreeMap<u32, usize>> = BTreeMap::new();
    for node in sectors.nodes.values() {
        let id = node.country();
        let g = groups.entry(id).or_default();
        g.0 += 1;
        g.1 += node.position[0];
        g.2 += node.position[2];
        let nearest = library.countries.iter().min_by(|a, b| {
            let d = |c: &scs_map::CountryDef| {
                (node.position[0] - c.position[0]).hypot(node.position[2] - c.position[1])
            };
            d(a).total_cmp(&d(b))
        });
        if let Some(c) = nearest {
            if c.id == id {
                *nearest_own.entry(id).or_default() += 1;
            } else {
                *nearest_other
                    .entry(id)
                    .or_default()
                    .entry(c.id)
                    .or_default() += 1;
            }
        }
    }
    for (id, (count, sx, sz)) in &groups {
        let middle = [sx / *count as f64, sz / *count as f64];
        let def = library.countries.iter().find(|c| c.id == *id);
        let own = nearest_own.get(id).copied().unwrap_or(0) as f64 * 100.0 / *count as f64;
        let other = nearest_other
            .get(id)
            .and_then(|m| m.iter().max_by_key(|(_, n)| **n))
            .and_then(|(other, _)| library.countries.iter().find(|c| c.id == *other))
            .map_or("-", |c| c.key.as_str());
        match def {
            Some(c) => println!(
                "  id {id:>2} {:<14} {count:>7} nodes, {own:>5.1}% nearest to its own label, else mostly {other}",
                c.key,
            ),
            None => println!(
                "  id {id:>2} {:<14} {count:>7} nodes, middle x {:>8.0} z {:>8.0}; no country has this id",
                "?", middle[0], middle[1]
            ),
        }
    }
    // Roads: how many have a country at an end node, at both, at neither.
    let (mut at_start, mut at_end, mut both, mut neither, mut disagree) = (0, 0, 0, 0, 0);
    for (road, _, _) in &sectors.roads {
        let country = |uid: u64| sectors.nodes.get(&uid).map_or(0, scs_map::Node::country);
        let (a, b) = (country(road.start_node), country(road.end_node));
        match (a != 0, b != 0) {
            (true, true) => {
                both += 1;
                if a != b {
                    disagree += 1;
                }
            }
            (true, false) => at_start += 1,
            (false, true) => at_end += 1,
            (false, false) => neither += 1,
        }
    }
    println!(
        "roads: {} in all; a country at both end nodes {both} (differing {disagree}), at the start only {at_start}, at the end only {at_end}, at neither {neither}",
        sectors.roads.len()
    );
    let without: Vec<&str> = library
        .countries
        .iter()
        .filter(|c| !groups.contains_key(&c.id))
        .map(|c| c.key.as_str())
        .collect();
    println!("countries with no node: {}", without.join(", "));
    Ok(ExitCode::SUCCESS)
}
