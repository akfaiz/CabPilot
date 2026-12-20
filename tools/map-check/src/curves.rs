//! `map-check curves <game folder>`: does the navigation curve table of every
//! prefab descriptor read as it should?
//!
//! Three things must hold for a real descriptor: the table fits the file and
//! its entries are `0x84` bytes (the header's own offsets say so); the curves
//! in a node's input slots start at that node and those in its output slots
//! end at it; and `next` links join a curve's end to the start of the next.

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::PrefabDescriptor;
use scs_world::Library;

/// Farthest a lane's end may be from its node: lanes sit beside the node's
/// centre by up to half the road width.
const NODE_REACH_M: f32 = 12.0;
/// Farthest a curve's end may be from the start of its next curve.
const JOIN_REACH_M: f32 = 0.5;

#[derive(Default)]
struct Tally {
    descriptors: usize,
    with_curves: usize,
    without_curves: usize,
    header_without_table: usize,
    slots_checked: usize,
    slots_far: usize,
    joins_checked: usize,
    joins_far: usize,
    nodes_without_inputs: usize,
    nodes_without_outputs: usize,
    size_mismatch: usize,
}

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let _ = dir;
    let mut by_version: BTreeMap<i32, Tally> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut worst: Vec<String> = Vec::new();
    for def in library.defs.values() {
        if !seen.insert(def.descriptor.clone()) {
            continue;
        }
        let Ok(data) = vfs.read(&def.descriptor) else {
            continue;
        };
        let Ok(d) = PrefabDescriptor::parse(&data) else {
            continue;
        };
        let t = by_version.entry(d.version).or_default();
        t.descriptors += 1;
        // The table size the header implies: the next table starts where this one ends.
        let u32_at = |at: usize| -> Option<usize> {
            data.get(at..at + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize)
        };
        let shift = usize::from(d.version > 21) * 4;
        if d.nav_curves > 0
            && let (Some(start), Some(end)) = (u32_at(0x30 + shift), u32_at(0x34 + shift))
            && end > start
            && end - start != d.nav_curves * 0x84
        {
            t.size_mismatch += 1;
        }
        if d.curves.is_empty() {
            if d.nav_curves > 0 {
                t.header_without_table += 1;
            }
            t.without_curves += 1;
            continue;
        }
        t.with_curves += 1;
        for (k, node) in d.nodes.iter().enumerate() {
            let lanes = &d.node_lanes[k];
            if lanes.inputs.is_empty() {
                t.nodes_without_inputs += 1;
            }
            if lanes.outputs.is_empty() {
                t.nodes_without_outputs += 1;
            }
            for &c in &lanes.inputs {
                t.slots_checked += 1;
                let curve = &d.curves[c as usize];
                let gap =
                    (curve.start[0] - node.position[0]).hypot(curve.start[1] - node.position[1]);
                if gap > NODE_REACH_M {
                    t.slots_far += 1;
                    if worst.len() < 8 {
                        worst.push(format!(
                            "{}: node {k} input curve {c} starts {gap:.1} m away",
                            def.descriptor
                        ));
                    }
                }
            }
            for &c in &lanes.outputs {
                t.slots_checked += 1;
                let curve = &d.curves[c as usize];
                let gap = (curve.end[0] - node.position[0]).hypot(curve.end[1] - node.position[1]);
                if gap > NODE_REACH_M {
                    t.slots_far += 1;
                    if worst.len() < 8 {
                        worst.push(format!(
                            "{}: node {k} output curve {c} ends {gap:.1} m away",
                            def.descriptor
                        ));
                    }
                }
            }
        }
        for (i, curve) in d.curves.iter().enumerate() {
            for &n in &curve.next {
                t.joins_checked += 1;
                let next = &d.curves[n as usize];
                let gap = (curve.end[0] - next.start[0]).hypot(curve.end[1] - next.start[1]);
                if gap > JOIN_REACH_M {
                    t.joins_far += 1;
                    if worst.len() < 8 {
                        worst.push(format!(
                            "{}: curve {i} ends {gap:.2} m from its next curve {n}",
                            def.descriptor
                        ));
                    }
                }
            }
        }
    }
    for (version, t) in &by_version {
        println!(
            "version {version}: {} descriptors, {} with curves, {} without ({} announce curves but have no readable table), size mismatches {}",
            t.descriptors, t.with_curves, t.without_curves, t.header_without_table, t.size_mismatch
        );
        println!(
            "    lane slots {} checked, {} farther than {NODE_REACH_M} m from their node; joins {} checked, {} farther than {JOIN_REACH_M} m; nodes without inputs {}, without outputs {}",
            t.slots_checked,
            t.slots_far,
            t.joins_checked,
            t.joins_far,
            t.nodes_without_inputs,
            t.nodes_without_outputs
        );
    }
    for line in worst {
        println!("  {line}");
    }
    Ok(ExitCode::SUCCESS)
}
