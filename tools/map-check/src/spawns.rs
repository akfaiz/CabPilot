//! `map-check spawns <game folder>`: the spawn points of the prefab descriptors,
//! by the folder the descriptor lives in, with the `u32` found at 0x1c of each
//! 0x20-byte spawn point. A diagnostic for working out which type value means
//! "gas station", "parking" and so on: a type that is in every gas station
//! folder and in no other is that type.

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_world::{Library, Sectors};

const SPAWN_LEN: usize = 0x20;

/// Prefabs by 200 m cell: x, z and the descriptor's folder.
type Cells = std::collections::HashMap<(i32, i32), Vec<(f64, f64, String)>>;

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    point_census(&library, &mut vfs);
    // folder -> (descriptors, descriptors with spawn points, type -> count)
    let mut folders: BTreeMap<String, (usize, usize, BTreeMap<u32, usize>)> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for def in library.defs.values() {
        if !seen.insert(def.descriptor.clone()) {
            continue;
        }
        let Ok(data) = vfs.read(&def.descriptor) else {
            continue;
        };
        let parts: Vec<&str> = def.descriptor.split('/').collect();
        let folder = parts[..parts.len().saturating_sub(1).min(2)].join("/");
        let entry = folders.entry(folder).or_default();
        entry.0 += 1;
        let u32_at = |at: usize| -> Option<u32> {
            data.get(at..at + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
        };
        let Some(version) = u32_at(0) else { continue };
        let table_at = if version > 0x15 { 0x40 } else { 0x3c };
        let (Some(count), Some(offset)) = (u32_at(0x14), u32_at(table_at)) else {
            continue;
        };
        let (count, offset) = (count as usize, offset as usize);
        if count == 0 || count > 10_000 || offset + count * SPAWN_LEN > data.len() {
            continue;
        }
        entry.1 += 1;
        for i in 0..count {
            if let Some(kind) = u32_at(offset + i * SPAWN_LEN + 0x1c) {
                *entry.2.entry(kind).or_default() += 1;
            }
        }
    }
    for (folder, (total, with_spawns, types)) in &folders {
        if types.is_empty() {
            continue;
        }
        println!("{folder}: {total} descriptors, {with_spawns} with spawn points; types {types:?}");
    }
    // How many of each folder's prefabs are placed on the map (hidden ones apart).
    let sectors = Sectors::load(&mut vfs, dir)?;
    facility_census(&library, &sectors);
    let mut placed: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for prefab in &sectors.prefabs {
        let Some(def) = library.defs.get(&prefab.token) else {
            continue;
        };
        let parts: Vec<&str> = def.descriptor.split('/').collect();
        let folder = parts[..parts.len().saturating_sub(1).min(2)].join("/");
        let entry = placed.entry(folder).or_default();
        if prefab.hidden {
            entry.1 += 1;
        } else {
            entry.0 += 1;
        }
    }
    println!("-- placed prefabs per folder (visible, hidden)");
    for (folder, (visible, hidden)) in &placed {
        println!("{folder}: {visible}, {hidden}");
    }
    // Which prefab folder each service type sits at: the nearest placed prefab
    // (junction pieces apart) within 150 m of the service's node.
    let skip = ["cross", "fork", "round", "bridge", "level_crossing"];
    let mut cells: Cells = Default::default();
    for prefab in &sectors.prefabs {
        let Some(def) = library.defs.get(&prefab.token) else {
            continue;
        };
        if skip.iter().any(|k| def.descriptor.contains(k)) {
            continue;
        }
        let parts: Vec<&str> = def.descriptor.split('/').collect();
        let folder = parts[..parts.len().saturating_sub(1).min(2)].join("/");
        let (x, z) = (f64::from(prefab.position[0]), f64::from(prefab.position[2]));
        cells
            .entry(((x / 200.0).floor() as i32, (z / 200.0).floor() as i32))
            .or_default()
            .push((x, z, folder));
    }
    let mut services: BTreeMap<(u8, String), usize> = BTreeMap::new();
    for service in &sectors.services {
        let folder = sectors
            .nodes
            .get(&service.node)
            .and_then(|node| {
                let (x, z) = (node.position[0], node.position[2]);
                let (cx, cz) = ((x / 200.0).floor() as i32, (z / 200.0).floor() as i32);
                let mut best: Option<(f64, &String)> = None;
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        for (px, pz, folder) in cells.get(&(cx + dx, cz + dz)).into_iter().flatten()
                        {
                            let d = (px - x).hypot(pz - z);
                            if d <= 150.0 && best.is_none_or(|(b, _)| d < b) {
                                best = Some((d, folder));
                            }
                        }
                    }
                }
                best.map(|(_, f)| f.clone())
            })
            .unwrap_or_else(|| "(no prefab within 150 m)".into());
        if let (Ok(near), Some(node)) = (
            std::env::var("MAP_CHECK_SERVICES"),
            sectors.nodes.get(&service.node),
        ) {
            let v: Vec<f64> = near
                .split(',')
                .filter_map(|p| p.trim().parse().ok())
                .collect();
            if let [x, z, r] = v[..]
                && (node.position[0] - x).hypot(node.position[2] - z) <= r
            {
                println!(
                    "service type {} at {:.0},{:.0}: {folder}",
                    service.kind, node.position[0], node.position[2]
                );
            }
        }
        *services.entry((service.kind, folder)).or_default() += 1;
    }
    println!("-- service items by type and the nearest prefab folder");
    for ((kind, folder), count) in &services {
        println!("type {kind}: {folder}: {count}");
    }
    // MAP_CHECK_COMPANIES="x,z,radius": company sites within that many meters of
    // a point, by name, to find reference points on the game's own map.
    if let Ok(near) = std::env::var("MAP_CHECK_COMPANIES") {
        let v: Vec<f64> = near
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if let [x, z, r] = v[..] {
            for company in &sectors.companies {
                let (dx, dz) = (
                    f64::from(company.position[0]) - x,
                    f64::from(company.position[2]) - z,
                );
                if dx.hypot(dz) <= r {
                    println!(
                        "company {} at {:.0},{:.0}",
                        scs_map::token_to_string(company.token),
                        company.position[0],
                        company.position[2]
                    );
                }
            }
        }
    }
    // MAP_CHECK_NEAR="x,z,radius": the placed prefabs within that many meters of
    // a point, by descriptor, to match a place on the game's own map.
    if let Ok(near) = std::env::var("MAP_CHECK_NEAR") {
        let v: Vec<f64> = near
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if let [x, z, r] = v[..] {
            let skip: Vec<String> = std::env::var("MAP_CHECK_SKIP")
                .map(|v| v.split(',').map(str::to_owned).collect())
                .unwrap_or_else(|_| {
                    ["cross", "fork", "round", "bridge", "level_crossing"]
                        .map(str::to_owned)
                        .to_vec()
                });
            for prefab in &sectors.prefabs {
                let Some(def) = library.defs.get(&prefab.token) else {
                    continue;
                };
                let (dx, dz) = (
                    f64::from(prefab.position[0]) - x,
                    f64::from(prefab.position[2]) - z,
                );
                if dx.hypot(dz) > r || skip.iter().any(|k| def.descriptor.contains(k.as_str())) {
                    continue;
                }
                println!(
                    "{:8.0} {:8.0} {}{}",
                    prefab.position[0],
                    prefab.position[2],
                    def.descriptor,
                    if prefab.hidden { " (hidden)" } else { "" }
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// How many spawn points of each type, and trigger points of each action, the
/// parsed descriptors hold (each descriptor once).
fn point_census(library: &Library, vfs: &mut scs_vfs::Vfs) {
    let mut spawns: BTreeMap<u32, usize> = BTreeMap::new();
    let mut triggers: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for def in library.defs.values() {
        if !seen.insert(def.descriptor.clone()) {
            continue;
        }
        let Ok(data) = vfs.read(&def.descriptor) else {
            continue;
        };
        let Ok(parsed) = scs_map::PrefabDescriptor::parse(&data) else {
            continue;
        };
        for spawn in &parsed.spawn_points {
            *spawns.entry(spawn.kind).or_default() += 1;
        }
        for trigger in &parsed.trigger_points {
            *triggers
                .entry(scs_map::token_to_string(trigger.action))
                .or_default() += 1;
        }
    }
    println!("-- spawn points by type: {spawns:?}");
    println!("-- trigger points by action: {triggers:?}");
}

/// The facilities the build would draw, by kind; with `MAP_CHECK_BEDS="x,z;x,z"`
/// the distance from each given point to the nearest parking place and to the
/// nearest facility of any kind.
fn facility_census(library: &Library, sectors: &Sectors) {
    let all = scs_world::facilities(library, sectors);
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &all {
        *by_kind.entry(f.kind.name()).or_default() += 1;
    }
    println!("-- facilities by kind: {by_kind:?}");
    println!(
        "-- overlays: {} (parking {}, landmark {}, road {}), triggers: {}",
        sectors.overlays.len(),
        sectors.overlays.iter().filter(|o| o.kind == 1).count(),
        sectors.overlays.iter().filter(|o| o.kind == 4).count(),
        sectors.overlays.iter().filter(|o| o.kind == 0).count(),
        sectors.triggers.len()
    );
    // How many service items of each type have a facility of the matching kind
    // within 60 m (gas: type 0, service: type 1, dealer: 2, recruitment: 5).
    for (service_kind, facility) in [
        (0_u8, scs_world::FacilityKind::Gas),
        (1, scs_world::FacilityKind::Service),
        (2, scs_world::FacilityKind::Dealer),
        (5, scs_world::FacilityKind::Recruitment),
    ] {
        let (mut total, mut matched) = (0_usize, 0_usize);
        for service in sectors.services.iter().filter(|s| s.kind == service_kind) {
            let Some(node) = sectors.nodes.get(&service.node) else {
                continue;
            };
            total += 1;
            if all.iter().any(|f| {
                f.kind == facility
                    && (f.position[0] - node.position[0]).hypot(f.position[1] - node.position[2])
                        < 60.0
            }) {
                matched += 1;
            }
        }
        println!(
            "-- service type {service_kind}: {matched} of {total} have a {facility:?} within 60 m"
        );
    }
    println!(
        "-- ferry terminals: {} ports, {} trains; viewpoints: {}",
        sectors.ferries.iter().filter(|f| !f.train).count(),
        sectors.ferries.iter().filter(|f| f.train).count(),
        sectors.viewpoints.len()
    );
    rest_area_links(library, sectors);
    if let Ok(near) = std::env::var("MAP_CHECK_HIDDEN") {
        let v: Vec<f64> = near
            .split(',')
            .filter_map(|t| t.trim().parse().ok())
            .collect();
        if let [x, z, r] = v[..] {
            // Roads (visible, hidden) and prefabs (visible, hidden) near a point.
            let near_pt = |p: [f32; 3]| (f64::from(p[0]) - x).hypot(f64::from(p[2]) - z) <= r;
            let roads = sectors.roads.iter().filter(|(_, _, p)| near_pt(*p));
            let (hidden_roads, shown_roads) =
                roads.fold(
                    (0, 0),
                    |(h, s), (_, hidden, _)| {
                        if *hidden { (h + 1, s) } else { (h, s + 1) }
                    },
                );
            let prefabs = sectors.prefabs.iter().filter(|p| near_pt(p.position));
            let (hidden_prefabs, shown_prefabs) =
                prefabs.fold(
                    (0, 0),
                    |(h, s), p| {
                        if p.hidden { (h + 1, s) } else { (h, s + 1) }
                    },
                );
            println!(
                "-- within {r} m of ({x}, {z}): roads {shown_roads} shown, {hidden_roads} hidden; prefabs {shown_prefabs} shown, {hidden_prefabs} hidden"
            );
        }
    }
    println!(
        "-- roads: {} ({} hidden); prefabs: {} ({} hidden)",
        sectors.roads.len(),
        sectors.roads.iter().filter(|r| r.1).count(),
        sectors.prefabs.len(),
        sectors.prefabs.iter().filter(|p| p.hidden).count()
    );
    let Ok(beds) = std::env::var("MAP_CHECK_BEDS") else {
        return;
    };
    for point in beds.split(';') {
        let mut it = point
            .split(',')
            .filter_map(|v| v.trim().parse::<f64>().ok());
        let (Some(x), Some(z)) = (it.next(), it.next()) else {
            continue;
        };
        let nearest = |parking_only: bool| {
            all.iter()
                .filter(|f| !parking_only || f.kind == scs_world::FacilityKind::Parking)
                .map(|f| (f.position[0] - x).hypot(f.position[1] - z))
                .fold(f64::INFINITY, f64::min)
        };
        println!(
            "bed ({x:.0}, {z:.0}): nearest parking {:.0} m, nearest facility {:.0} m",
            nearest(true),
            nearest(false)
        );
    }
}

/// For the placed prefabs that hold a `hud_parking` trigger point: how many of
/// their road links are drawn and how many the control-link rule drops, by
/// descriptor path (the top of the list).
fn rest_area_links(library: &Library, sectors: &Sectors) {
    let parking = scs_map::string_to_token("hud_parking");
    let mut by_path: BTreeMap<String, (usize, usize, usize, usize)> = BTreeMap::new();
    for prefab in sectors.prefabs.iter().filter(|p| !p.hidden) {
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            continue;
        };
        if !descriptor
            .trigger_points
            .iter()
            .any(|t| Some(t.action) == parking)
        {
            continue;
        }
        let path = library
            .defs
            .get(&prefab.token)
            .map_or_else(|| "?".to_owned(), |d| d.descriptor.clone());
        let links = descriptor.road_links();
        let dropped = links
            .iter()
            .filter(|(i, j)| descriptor.is_control_link(*i, *j))
            .count();
        let entry = by_path.entry(path).or_default();
        entry.0 += 1;
        entry.1 += links.len();
        entry.2 += dropped;
        entry.3 = descriptor.map_points.len();
    }
    println!("-- prefabs with parking: path: placed, links, dropped as control links, points");
    let mut rows: Vec<_> = by_path.into_iter().collect();
    rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    for (path, (placed, links, dropped, points)) in rows.iter().take(25) {
        println!("   {path}: {placed}, {links}, {dropped}, {points}");
    }
}
