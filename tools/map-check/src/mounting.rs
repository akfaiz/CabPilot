//! What `map-check` prints about the mounts. The mounting itself is in
//! `scs_world::mounting`.

pub use scs_world::mounting::{Mounted, Sources, mount};

/// The one-line summary every command prints, then what did not mount.
pub fn print_summary(mounted: &Mounted) {
    println!(
        "mounted {} game archives ({} could not be opened) and {} mods",
        mounted.game_archives,
        mounted.game_failed.len(),
        mounted.mods
    );
    for (path, error) in &mounted.game_failed {
        println!("  not mounted: {}: {error}", path.display());
    }
}
