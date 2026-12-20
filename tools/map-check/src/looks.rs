//! `map-check looks`: do the road look definitions load, and does every road
//! item's look token find one?

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::{RoadLook, token_to_string};

use crate::world::{Library, Sectors};

/// "1+1" for one lane each way, "0+2" for two lanes on the right only.
pub fn layout(look: &RoadLook) -> String {
    format!("{}+{}", look.lanes_left.len(), look.lanes_right.len())
}

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let lib = Library::load(&mut vfs)?;
    println!(
        "road looks: {} definitions in {} files, {} distinct tokens, {} defined again with different content (first kept)",
        lib.look_total,
        lib.look_files,
        lib.looks.len(),
        lib.look_conflicts
    );
    let mut by_layout: BTreeMap<String, usize> = BTreeMap::new();
    let mut lane_types: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut no_size, mut size_not_lane_multiple, mut with_left_size) = (0_usize, 0_usize, 0_usize);
    for look in lib.looks.values() {
        *by_layout.entry(layout(look)).or_default() += 1;
        for lane in look.lanes_left.iter().chain(&look.lanes_right) {
            *lane_types.entry(lane.as_str()).or_default() += 1;
        }
        if look.size_left.is_none() || look.size_right.is_none() {
            no_size += 1;
        }
        let lanes = look.lanes_left.len().max(look.lanes_right.len()) as f32;
        if let Some(size) = look.size_left.filter(|_| lanes > 0.0) {
            with_left_size += 1;
            if (size - 4.5 * lanes).abs() > 1e-3 {
                size_not_lane_multiple += 1;
            }
        }
    }
    println!("looks by lanes left+right: {by_layout:?}");
    println!("lane types used: {} distinct", lane_types.len());
    println!(
        "{no_size} looks lack a side size; of the {with_left_size} that state a left size and have lanes, {size_not_lane_multiple} differ from 4.5 m times their lanes (so a side's width is not simply lanes times 4.5 m)"
    );

    let sectors = Sectors::load(&mut vfs, dir)?;
    let mut unresolved: BTreeMap<u64, usize> = BTreeMap::new();
    let mut by_road_layout: BTreeMap<String, usize> = BTreeMap::new();
    let mut widths: Vec<f32> = Vec::new();
    let (mut with_size, mut without_size) = (0_usize, 0_usize);
    let mut hidden = 0_usize;
    for (road, is_hidden, _) in &sectors.roads {
        if *is_hidden {
            hidden += 1;
        }
        match lib.looks.get(&road.look) {
            Some(look) => {
                *by_road_layout.entry(layout(look)).or_default() += 1;
                if look.size_left.is_some() && look.size_right.is_some() {
                    with_size += 1;
                    widths.push(look.width());
                } else {
                    without_size += 1;
                }
            }
            None => *unresolved.entry(road.look).or_default() += 1,
        }
    }
    let missing: usize = unresolved.values().sum();
    println!(
        "road items: {} ({hidden} hidden); {} have a look, {missing} do not ({} distinct tokens)",
        sectors.roads.len(),
        with_size + without_size,
        unresolved.len()
    );
    let mut top: Vec<_> = unresolved.iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    for (token, n) in top.iter().take(6) {
        println!("  no look: {} ({n} roads)", token_to_string(**token));
    }
    let mut layouts: Vec<_> = by_road_layout.into_iter().collect();
    layouts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("roads by lanes left+right: {layouts:?}");
    println!(
        "roads whose look states a width: {with_size} ({:.1} %); no width stated (a road template model gives it): {without_size}",
        100.0 * with_size as f64 / (with_size + without_size).max(1) as f64
    );
    widths.sort_by(f32::total_cmp);
    if let (Some(lo), Some(hi)) = (widths.first(), widths.last()) {
        println!(
            "of those, width (both sides and the middle gap): min {lo:.1} m, median {:.1} m, max {hi:.1} m",
            widths[widths.len() / 2]
        );
    }
    Ok(if missing == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
