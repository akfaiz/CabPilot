//! Builds a CabPilot tile package, manifest and route graph without modifying
//! the game's files. Shared by the `map-build` program (`main.rs`) and the desktop app.
//!
//! ```text
//! map-build build <game folder> --out <package.pmtiles> --user-dir <game user folder> --profile <ID> --profile-file <profile.sii>
//!           [--dir map/europe] [--bounds minx,minz,maxx,maxz] [--min-zoom N] [--max-zoom N] [--module europe]
//!           [--coast auto|background|roads] [--without shading,water,elevation,buildings]
//! map-build profiles --user-dir <game user folder> [--game-dir <game folder>] [--root <profiles folder>]... [--only <ID>]
//! map-build checkpoints --profile <ID> [--root <profiles folder>]...
//! map-build identity <game.log.txt>
//! map-build profile <profile.sii>
//! ```
//!
//! The mods and the map module are the ones the profile's own file lists; the
//! installation provides its base archives, installed DLCs and version; the
//! package is labelled with the profile.
//!
//! Next to the package it writes `<package>.cabroute`, the road graph that
//! routes are computed on.
//!
//! `profiles` reads each profile under the roots and says what its map would be made from. `checkpoints` reads those
//! still ahead of the in-game GPS from the newest saved game of a profile. Besides the lines a person
//! reads, `build`, `profiles` and `checkpoints` print the messages of [`cabpilot_protocol::builder`] for the desktop service.
//!
//! Writes the vector PMTiles package and its manifest: zoom 6
//! (4 where the map goes on to the whole world) to 14 unless `--min-zoom` / `--max-zoom` say otherwise. `--bounds` keeps
//! only roads and areas that touch the box (game meters, x east, z south);
//! without it the whole map is built.

mod build;
mod checkpoints;
mod icons;
mod lanes;
mod profiles;
mod route;

use std::process::ExitCode;

use cabpilot_protocol::builder::BuilderEvent;

pub use checkpoints::saved_checkpoints;
pub use profiles::{ProfilesRequest, read_profiles};

const USAGE: &str = "usage:
  map-build build <game folder> --out <package.pmtiles> --user-dir <game user folder> --profile <ID> --profile-file <profile.sii>
            [--dir map/europe] [--bounds minx,minz,maxx,maxz] [--min-zoom N] [--max-zoom N] [--module europe]
            [--coast auto|background|roads] [--without shading,water,elevation,buildings]
  map-build profiles --user-dir <game user folder> [--game-dir <game folder>] [--root <profiles folder>]... [--only <ID>]
  map-build checkpoints --profile <ID> [--root <profiles folder>]...
  map-build identity <game.log.txt>
  map-build profile <profile.sii>";

/// Runs the tool with `args` (the command line without the program name) and
/// gives its exit code. The `map-build` program and the desktop app (started
/// with `--map-build`) both call this.
pub fn main_with_args(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("map-build: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    match command.as_str() {
        "build" => build::run(rest),
        "profiles" => profiles::run(rest),
        "checkpoints" => checkpoints::run(rest),
        "identity" => {
            let [log] = rest else {
                return Err(USAGE.into());
            };
            let path = std::path::Path::new(log);
            let text = scs_vfs::active_map::read_log(path).map_err(|e| e.to_string())?;
            let active = scs_vfs::active_map::active_map(&text, path, None)?;
            println!(
                "{}: {} base archives, {} mods; sourceMapId {}",
                active.module,
                active.base_count,
                active.mod_count(),
                active.source_id()?
            );
            match &active.profile {
                Some(profile) => println!("profile {} ({})", profile.name, profile.id),
                None => println!("the log does not name the profile"),
            }
            if active.session.is_none() {
                println!("log has no CabPilot IPC session marker; offline build only");
            }
            Ok(())
        }
        "profile" => {
            let [path] = rest else {
                return Err(USAGE.into());
            };
            let file = scs_vfs::read_profile_file(std::path::Path::new(path))
                .map_err(|e| e.to_string())?;
            println!(
                "profile {} (map {}): {} active mods",
                file.name.as_deref().unwrap_or("(unnamed)"),
                file.map_module.as_deref().unwrap_or("?"),
                file.active_mods.len()
            );
            for m in &file.active_mods {
                println!("  {} | {}", m.name, m.display);
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// Says `event` to the service that runs this tool.
fn tell(event: &BuilderEvent) {
    if let Some(line) = event.to_line() {
        println!("{line}");
    }
}
