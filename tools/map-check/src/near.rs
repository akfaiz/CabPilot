//! `map-check near <game folder> <x> <z> [radius]`: the prefabs placed around a
//! point, with their names and descriptor paths. For finding out what a shape
//! on a map is.

use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::token_to_string;
use scs_world::{Library, Sectors, place, shape_of};

pub fn run(
    game: &str,
    sources: &Sources,
    dir: &str,
    x: f64,
    z: f64,
    radius: f64,
) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    let mut found = Vec::new();
    for prefab in &sectors.prefabs {
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            continue;
        };
        let Some(world) = sectors.nodes_of(prefab, descriptor) else {
            continue;
        };
        let Some(placement) = place(descriptor, &world, prefab.origin) else {
            continue;
        };
        let shape = shape_of(descriptor, &placement);
        let nearest = shape
            .roads
            .iter()
            .chain(&shape.control)
            .flat_map(|(a, b)| [*a, *b])
            .map(|p| (p[0] - x).hypot(p[1] - z))
            .fold(f64::MAX, f64::min);
        if nearest <= radius {
            let def = library.defs.get(&prefab.token);
            found.push((
                nearest,
                def.map_or_else(|| token_to_string(prefab.token), |d| d.name.clone()),
                def.map_or(String::new(), |d| d.descriptor.clone()),
                prefab.hidden,
                descriptor.nodes.len(),
                shape.roads.len(),
                shape.control.len(),
            ));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!(
        "{} prefabs with a road line within {radius} m of ({x}, {z}):",
        found.len()
    );
    for (d, name, path, hidden, nodes, roads, control) in found {
        println!(
            "  {d:>6.1} m  {name}  [{path}]  {nodes} nodes, {roads} road links, {control} control links{}",
            if hidden { ", hidden" } else { "" }
        );
    }
    let areas = areas_near(&sectors, x, z, radius);
    println!("{} map areas with a node within {radius} m:", areas.len());
    for (d, color, flags, hidden, nodes) in areas {
        println!(
            "  {d:>6.1} m  color {color}, flags {flags:#010x}, {nodes} nodes{}",
            if hidden { ", hidden" } else { "" }
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// Map areas (flat polygons the game's map fills) that have a node within
/// `radius` of the point, nearest first.
fn areas_near(sectors: &Sectors, x: f64, z: f64, radius: f64) -> Vec<(f64, u32, u32, bool, usize)> {
    let mut out = Vec::new();
    for area in &sectors.map_areas {
        let nearest = area
            .nodes
            .iter()
            .filter_map(|uid| sectors.nodes.get(uid))
            .map(|n| (n.position[0] - x).hypot(n.position[2] - z))
            .fold(f64::MAX, f64::min);
        if nearest <= radius {
            out.push((
                nearest,
                area.color,
                area.flags,
                area.hidden,
                area.nodes.len(),
            ));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}
