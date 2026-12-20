//! `map-check items <game folder> <Kind>...`: what the bodies of the given item
//! kinds hold, to find where a token or a type sits. For each kind: how many
//! items, and for every 8-byte-aligned-at-1 offset of the first 0x20 bytes of the
//! body, the most common `u64` read there as a token string. A diagnostic for
//! working out layouts, not a check.

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::{Sector, token_to_string};

const HEADER: usize = 0x34;

pub fn run(
    game: &str,
    sources: &Sources,
    dir: &str,
    kinds: &[&String],
) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let listing = vfs.list(dir).map_err(|e| format!("{dir}: {e}"))?;
    // kind -> offset -> value -> count; and kind -> body length -> count
    let mut counts: BTreeMap<String, BTreeMap<usize, BTreeMap<u64, usize>>> = BTreeMap::new();
    let mut lengths: BTreeMap<String, BTreeMap<usize, usize>> = BTreeMap::new();
    let mut samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // kind -> offset -> single byte -> count (`MAP_CHECK_BYTES=1` prints the few-valued ones)
    // overlay type byte and token -> count (`MAP_CHECK_BYTES=1`)
    let mut overlay_types: BTreeMap<(u8, String), usize> = BTreeMap::new();
    let mut bytes: BTreeMap<String, BTreeMap<usize, BTreeMap<u8, usize>>> = BTreeMap::new();
    for file in listing.files.iter().filter(|f| f.ends_with(".base")) {
        let path = format!("{dir}/{file}");
        let data = vfs.read(&path).map_err(|e| format!("{path}: {e}"))?;
        let Ok(sector) = Sector::parse(&data) else {
            continue;
        };
        for item in &sector.items {
            let kind = format!("{:?}", item.kind);
            if !kinds.iter().any(|k| k.eq_ignore_ascii_case(&kind)) {
                continue;
            }
            let body = &data[item.offset + HEADER..item.offset + item.len];
            *lengths
                .entry(kind.clone())
                .or_default()
                .entry(body.len())
                .or_default() += 1;
            if kind == "MapOverlay" && body.len() >= 13 {
                let token = u64::from_le_bytes(body[5..13].try_into().expect("8 bytes"));
                *overlay_types
                    .entry((body[1], token_to_string(token)))
                    .or_default() += 1;
            }
            let sample = samples.entry(kind.clone()).or_default();
            if sample.len() < 6 {
                sample.push(
                    body.iter()
                        .take(0x24)
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
            for (at, byte) in body.iter().enumerate().take(0x20) {
                *bytes
                    .entry(kind.clone())
                    .or_default()
                    .entry(at)
                    .or_default()
                    .entry(*byte)
                    .or_default() += 1;
            }
            for at in 0..body.len().saturating_sub(7).min(0x20) {
                let v = u64::from_le_bytes(body[at..at + 8].try_into().expect("8 bytes"));
                *counts
                    .entry(kind.clone())
                    .or_default()
                    .entry(at)
                    .or_default()
                    .entry(v)
                    .or_default() += 1;
            }
        }
    }
    // `MAP_CHECK_TOP=40` shows more of the most common values.
    let top_n = std::env::var("MAP_CHECK_TOP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6_usize);
    // `MAP_CHECK_GREP=ico` keeps only tokens that contain the text.
    let grep = std::env::var("MAP_CHECK_GREP").unwrap_or_default();
    for (kind, offsets) in &counts {
        println!("== {kind}: body lengths {:?}", lengths[kind]);
        for s in &samples[kind] {
            println!("   {s}");
        }
        if std::env::var("MAP_CHECK_BYTES").is_ok() {
            for (at, values) in &bytes[kind] {
                if values.len() <= 40 {
                    println!("   byte +{at:#04x}: {values:?}");
                }
            }
        }
        for (at, values) in offsets {
            // Interesting offsets: few distinct values that read as a token.
            let mut top: Vec<(&u64, &usize)> = values.iter().collect();
            top.sort_by(|a, b| b.1.cmp(a.1));
            let readable: Vec<String> = top
                .iter()
                .take(top_n)
                .filter_map(|(v, n)| {
                    let s = token_to_string(**v);
                    (s.len() >= 3 && !s.contains('?') && s.len() <= 12 && s.contains(grep.as_str()))
                        .then(|| format!("{s}x{n}"))
                })
                .collect();
            if readable.len() >= 2 {
                println!(
                    "   +{at:#04x}: {} distinct; {}",
                    values.len(),
                    readable.join(", ")
                );
            }
        }
    }
    if std::env::var("MAP_CHECK_BYTES").is_ok() {
        for ((kind, token), count) in &overlay_types {
            println!("overlay type {kind}: {token} x{count}");
        }
    }
    Ok(ExitCode::SUCCESS)
}
