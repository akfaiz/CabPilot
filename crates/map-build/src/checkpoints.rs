//! `map-build checkpoints`: the checkpoints a player put on the in-game map, from the newest saved game of a profile.
//!
//! A saved game is untrusted input, so the service asks for it from this child process and never reads one itself. The
//! save is read, never written.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use cabpilot_protocol::builder::BuilderEvent;

/// What the arguments of the `checkpoints` command ask for.
pub fn saved_checkpoints(args: &[String]) -> Result<BuilderEvent, String> {
    let mut profile = None;
    let mut roots = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = || iter.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--profile" => profile = Some(value()?),
            "--root" => roots.push(PathBuf::from(value()?)),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    let profile = profile.ok_or("--profile is needed")?;
    let (save, at) =
        scs_vfs::newest_save(&roots, &profile).ok_or("the profile has no saved game")?;
    let points = scs_vfs::read_checkpoints(&save).map_err(|e| e.to_string())?;
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok(BuilderEvent::Checkpoints {
        saved_ms: u64::try_from(since.as_millis()).unwrap_or(0),
        points,
    })
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let found = saved_checkpoints(args)?;
    println!("{}", found.to_line().ok_or("the points are not numbers")?);
    Ok(())
}
