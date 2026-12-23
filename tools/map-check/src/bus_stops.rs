//! `map-check bus-stops <game folder> [<x> <z>]`: the coach stops of the map: the
//! city each serves, its flags, the prefab it belongs to and the nearest viewpoint,
//! and how many stops a city has. With a point, only the stops around it.

use std::collections::{BTreeMap, HashMap};
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::token_to_string;
use scs_world::{Library, Sectors};

/// How far from the point asked for a stop is still listed, in meters.
const AROUND_M: f64 = 3000.0;

pub fn run(
    game: &str,
    sources: &Sources,
    dir: &str,
    around: Option<[f64; 2]>,
) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    let prefabs: HashMap<u64, u64> = (sectors.prefabs.iter())
        .map(|prefab| (prefab.uid, prefab.token))
        .collect();
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut per_city: BTreeMap<String, usize> = BTreeMap::new();
    let (mut on_node, mut in_prefab) = (0_usize, 0_usize);
    for stop in &sectors.bus_stops {
        let city = token_to_string(stop.city);
        *per_city.entry(city.clone()).or_default() += 1;
        let node = sectors.nodes.get(&stop.node);
        on_node += usize::from(node.is_some());
        let at = node.map_or(
            [f64::from(stop.position[0]), f64::from(stop.position[2])],
            |n| [n.position[0], n.position[2]],
        );
        let prefab = prefabs.get(&stop.prefab);
        in_prefab += usize::from(prefab.is_some());
        if around.is_some_and(|here| far(here, at) > AROUND_M) {
            continue;
        }
        let name = prefab.map_or_else(
            || "none".to_owned(),
            |token| {
                (library.defs.get(token))
                    .map_or_else(|| token_to_string(*token), |d| d.name.clone())
            },
        );
        let viewpoint = (sectors.viewpoints.iter())
            .map(|(uid, p)| (*uid, far(at, [f64::from(p[0]), f64::from(p[2])])))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or_else(String::new, |(uid, away)| {
                let key = library.album.get(&uid).map_or("not in the album", |k| k);
                format!("{away:.0} m to viewpoint {key}")
            });
        println!(
            "  {city:<12} flags {:#010x} at {:.1} {:.1}{}  prefab {name}  {viewpoint}",
            stop.flags,
            at[0],
            at[1],
            around.map_or_else(String::new, |here| format!(
                " ({:.0} m away)",
                far(here, at)
            )),
        );
    }
    println!(
        "{} coach stops: {on_node} on a known node, {in_prefab} in a known prefab",
        sectors.bus_stops.len()
    );
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for (city, count) in &per_city {
        if !city.is_empty() {
            *sizes.entry(*count).or_default() += 1;
        }
    }
    println!("cities by how many stops they have: {sizes:?}");
    println!(
        "stops without a city: {}",
        per_city.get("").copied().unwrap_or(0)
    );
    Ok(ExitCode::SUCCESS)
}
