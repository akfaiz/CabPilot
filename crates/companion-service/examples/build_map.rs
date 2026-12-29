//! Run the service's map build job for real and print its states.
//!
//! ```text
//! cargo build -p map-build
//! cargo run -p companion-service --example build_map -- [--data-dir DIR] [--user-dir DIR] [--game-dir DIR] [--tool PATH]
//!     [--profile NAME] [--list-profiles] [--game ets2|ats]
//! ```
//!
//! Builds for a profile like the desktop's "Build map" button and publishes
//! into `DIR/maps`. Use a scratch `--data-dir`
//! unless you want the package among the real ones. `--profile NAME` builds for
//! that profile, from the mods in its own `profile.sii`;
//! `--list-profiles` prints the profiles, their mods and their maps.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use companion_service::{
    Game, GameSource, MapBuildSettings, MapBuildState, MapBuilder, ToolProcess,
};

fn option(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = PathBuf::from(
        option(&args, "--data-dir").unwrap_or_else(|| "target/build-map-data".into()),
    );
    let game = option(&args, "--game").map_or(Game::Ets2, |code| {
        Game::ALL
            .into_iter()
            .find(|game| game.code() == code)
            .expect("--game is ets2 or ats")
    });
    let user_dir = option(&args, "--user-dir")
        .map(PathBuf::from)
        .or_else(|| companion_service::paths::default_game_user_dir(game))
        .expect("no game user folder: pass --user-dir");
    let tool = option(&args, "--tool")
        .map(PathBuf::from)
        .unwrap_or_else(ToolProcess::beside_current_exe);
    let builder = MapBuilder::new(
        MapBuildSettings {
            games: vec![GameSource {
                game,
                user_dir,
                game_dir: option(&args, "--game-dir").map(PathBuf::from),
                profile_roots: companion_service::default_cloud_roots(game),
            }],
            maps_dir: data.join("maps"),
            staging_dir: data.join("maps-build"),
        },
        Arc::new(ToolProcess::new(tool)),
    );
    if args.iter().any(|a| a == "--list-profiles") {
        builder.refresh_profiles();
        for p in builder.profiles() {
            let mods = p.mods.as_ref().map_or_else(
                || "no readable profile file".to_owned(),
                |m| {
                    format!(
                        "{} mods, {}",
                        m.mod_count,
                        m.module.as_deref().unwrap_or("?")
                    )
                },
            );
            let blocked = p
                .blocked
                .as_ref()
                .map_or_else(|| "can build".to_owned(), |b| format!("blocked: {b:?}"));
            println!(
                "{} ({}) - {mods}; {blocked}; map: {:?}",
                p.name, p.id, p.map
            );
        }
        return;
    }
    let profile = scs_vfs::Profile::from_name(
        &option(&args, "--profile").expect("--profile NAME (or --list-profiles)"),
    )
    .expect("not a profile name")
    .id;
    builder.start(game, profile, Vec::new()).expect("start");
    let mut last = None;
    let mut last_percent = None;
    let started = std::time::Instant::now();
    loop {
        let state = builder.state();
        if last.as_ref() != Some(&state) {
            println!("{state:?}");
            last = Some(state.clone());
        }
        let percent = builder.percent();
        if matches!(state, MapBuildState::Running(_)) && last_percent != Some(percent) {
            println!("  {:>5.1} s  {percent}%", started.elapsed().as_secs_f32());
            last_percent = Some(percent);
        }
        if !matches!(state, MapBuildState::Running(_)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
