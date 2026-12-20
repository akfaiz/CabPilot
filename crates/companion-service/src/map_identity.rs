//! Attach the identity of the observed game load to the telemetry stream.
//! The plugin's session marker in the log must match the IPC generation.
//! All filesystem work runs on a separate blocking worker, never on the
//! telemetry polling thread or the UI. An unavailable log is not an error for
//! the gauges; the identity simply stays unknown.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cabpilot_protocol::messages::{GameKind, GameStatus, ProfileRef, TelemetrySnapshot};
use scs_vfs::active_map::IdentityIssue;

use crate::status::MapIdentityProblem;
use companion_server::telemetry::TelemetryHub;
use tokio::sync::watch;

const POLL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Match {
    session: String,
    source_id: String,
    /// The profile the game log says was selected for these mods.
    profile: Option<ProfileRef>,
    checked_at: Instant,
}

fn eligible(s: &TelemetrySnapshot) -> bool {
    s.game == GameKind::Ets2
        && matches!(s.game_status, GameStatus::Driving | GameStatus::Paused)
        && s.position.is_some()
}

fn tag(mut snapshot: TelemetrySnapshot, identity: Option<&Match>) -> TelemetrySnapshot {
    snapshot.source_map_id = identity
        .filter(|m| {
            eligible(&snapshot)
                && m.session == snapshot.session_id
                && m.checked_at.elapsed() <= POLL * 2
        })
        .map(|m| m.source_id.clone());
    snapshot.profile = identity
        .filter(|m| snapshot.source_map_id.is_some() && m.session == snapshot.session_id)
        .and_then(|m| m.profile.clone());
    snapshot
}

/// The live identity of `session`, or what an administrator can do about its absence.
fn resolve(log: &Path, session: &str) -> Result<Match, MapIdentityProblem> {
    let checked_at = Instant::now();
    let text = scs_vfs::active_map::read_log(log).map_err(|error| unreadable_log(log, &error))?;
    let mut profile = None;
    let source_id = scs_vfs::active_map::active_map(&text, log, None)
        .and_then(|active| {
            profile = active.profile.as_ref().map(|p| ProfileRef {
                id: p.id.clone(),
                name: p.name.clone(),
            });
            active.live_source_id(session)
        })
        .map_err(|reason| {
            describe(
                &scs_vfs::active_map::diagnose(&text, log, session)
                    .unwrap_or(IdentityIssue::Other(reason)),
            )
        })?;
    Ok(Match {
        session: session.to_owned(),
        source_id,
        profile,
        checked_at,
    })
}

fn unreadable_log(log: &Path, error: &std::io::Error) -> MapIdentityProblem {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => MapIdentityProblem {
            what: format!("The game log was not found at {}.", log.display()),
            recovery: "Start Euro Truck Simulator 2 once; it writes this file when it starts. \
                       If your Documents folder was moved, the log is somewhere else."
                .into(),
        },
        ErrorKind::WouldBlock | ErrorKind::Interrupted => MapIdentityProblem {
            what: "The game was writing its log.".into(),
            recovery: "Wait a few seconds.".into(),
        },
        _ => MapIdentityProblem {
            what: format!("The game log could not be read ({error})."),
            recovery: "Check that the file can be opened.".into(),
        },
    }
}

/// The words for each reason the identity can be missing.
fn describe(issue: &IdentityIssue) -> MapIdentityProblem {
    let (what, recovery) = match issue {
        IdentityIssue::PluginOutdated => (
            "The game loaded an old CabPilot plugin that cannot say which map is loaded."
                .to_owned(),
            "Close the game, install the current plugin in the game's plugins folder, then \
             start the game again."
                .to_owned(),
        ),
        IdentityIssue::PluginMissing => (
            "The game log does not show the CabPilot plugin.".to_owned(),
            "Check that cabpilot_telemetry.dll is in the game's plugins folder, then restart \
             the game."
                .to_owned(),
        ),
        IdentityIssue::OtherSession => (
            "The game log is from another run of the game.".to_owned(),
            "Wait a few seconds. If this stays, restart the game.".to_owned(),
        ),
        IdentityIssue::NoMapLoaded => (
            "The game log does not show a finished map load.".to_owned(),
            "Wait until the game has loaded your profile. If this stays, restart the game."
                .to_owned(),
        ),
        IdentityIssue::UnsupportedMod { name, reason } => (
            format!("The mod \"{name}\" cannot be identified ({reason})."),
            "Turn it off in the game's mod manager, or reinstall it, then restart the game."
                .to_owned(),
        ),
        IdentityIssue::ModHasMapData { name } => (
            format!(
                "The mod \"{name}\" is an unpacked folder that changes the map, which is not supported yet."
            ),
            "Use the packed (.scs) version of the mod, or turn it off, then restart the game."
                .to_owned(),
        ),
        IdentityIssue::FilesChanged => (
            "A game or mod file changed after the game started.".to_owned(),
            "Restart the game.".to_owned(),
        ),
        IdentityIssue::Other(reason) => (
            format!("The loaded map could not be identified ({reason})."),
            "Restart the game. If this repeats, report it.".to_owned(),
        ),
    };
    MapIdentityProblem { what, recovery }
}

/// One worker polls the log only while there is a live pose. A second task
/// forwards each source snapshot, and republishes on identity change without
/// inventing a new frame sequence. Both stop with the service's runtime.
#[cfg(windows)]
pub(crate) fn spawn(
    runtime: &tokio::runtime::Runtime,
    input: Arc<TelemetryHub>,
    output: Arc<TelemetryHub>,
    log: PathBuf,
    problem: crate::status::IdentityProblemSlot,
) {
    let (tx, mut rx) = watch::channel::<Option<Match>>(None);
    let poll_input = Arc::clone(&input);
    runtime.spawn(async move {
        // A problem is shown only once two polls in a row agree on it, so the
        // moments while the game is still writing its log stay quiet.
        let mut previous: Option<MapIdentityProblem> = None;
        loop {
            let snapshot = poll_input.current();
            let (result, found) = if eligible(&snapshot) {
                let session = snapshot.session_id.clone();
                let log = log.clone();
                match tokio::task::spawn_blocking(move || resolve(&log, &session)).await {
                    Ok(Ok(found)) => (Some(found), None),
                    Ok(Err(problem)) => (None, Some(problem)),
                    Err(_) => (None, None),
                }
            } else {
                (None, None)
            };
            *problem
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                found.clone().filter(|now| previous.as_ref() == Some(now));
            previous = found;
            tx.send_if_modified(|old| {
                if *old == result {
                    false
                } else {
                    *old = result;
                    true
                }
            });
            tokio::time::sleep(POLL).await;
        }
    });
    runtime.spawn(async move {
        let mut frames = input.subscribe();
        loop {
            let snapshot = (**frames.borrow_and_update()).clone();
            output.publish(tag(snapshot, rx.borrow_and_update().as_ref()));
            tokio::select! {
                result = frames.changed() => if result.is_err() { break; },
                result = rx.changed() => if result.is_err() { break; },
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use cabpilot_protocol::messages::Position;
    use companion_server::telemetry::disconnected_snapshot;

    #[test]
    fn identity_is_only_attached_to_matching_live_game_session() {
        let mut frame = disconnected_snapshot(1);
        frame.game = GameKind::Ets2;
        frame.game_status = GameStatus::Driving;
        frame.session_id = "session".into();
        frame.position = Some(Position {
            x: 0.,
            y: 0.,
            z: 0.,
            heading_rad: 0.,
            pitch_rad: 0.,
            roll_rad: 0.,
        });
        let m = Match {
            session: "session".into(),
            source_id: "source".into(),
            profile: Some(ProfileRef {
                id: "41686D6164".into(),
                name: "Ahmad".into(),
            }),
            checked_at: Instant::now(),
        };
        assert_eq!(
            tag(frame.clone(), Some(&m)).source_map_id.as_deref(),
            Some("source")
        );
        assert_eq!(
            tag(frame.clone(), Some(&m)).profile.map(|p| p.name),
            Some("Ahmad".to_owned())
        );
        assert_eq!(tag(frame.clone(), None).source_map_id, None);
        assert_eq!(tag(frame.clone(), None).profile, None);
        frame.session_id = "new".into();
        assert_eq!(tag(frame.clone(), Some(&m)).source_map_id, None);
        assert_eq!(tag(frame.clone(), Some(&m)).profile, None);
        frame.session_id = m.session.clone();
        frame.game_status = GameStatus::Stale;
        assert_eq!(tag(frame.clone(), Some(&m)).source_map_id, None);
        frame.game_status = GameStatus::Driving;
        frame.game = GameKind::Ats;
        assert_eq!(tag(frame, Some(&m)).source_map_id, None);
    }

    #[test]
    fn every_reason_says_what_is_wrong_and_what_to_do() {
        let issues = [
            IdentityIssue::PluginMissing,
            IdentityIssue::PluginOutdated,
            IdentityIssue::OtherSession,
            IdentityIssue::NoMapLoaded,
            IdentityIssue::UnsupportedMod {
                name: "Fancy Mod".into(),
                reason: "not downloaded".into(),
            },
            IdentityIssue::ModHasMapData {
                name: "Fancy Mod".into(),
            },
            IdentityIssue::FilesChanged,
            IdentityIssue::Other("odd".into()),
        ];
        let texts: Vec<_> = issues.iter().map(describe).collect();
        for problem in &texts {
            assert!(
                problem.what.ends_with('.') && problem.recovery.ends_with('.'),
                "{problem:?}"
            );
        }
        let distinct: std::collections::HashSet<_> = texts.iter().map(|p| &p.what).collect();
        assert_eq!(distinct.len(), texts.len(), "each reason reads differently");
        assert!(texts[4].what.contains("Fancy Mod") && texts[5].what.contains("Fancy Mod"));
        assert!(
            texts[1].recovery.contains("plugin"),
            "an old plugin says to install the new one"
        );
    }

    #[test]
    fn a_missing_log_names_the_file_and_a_busy_log_says_to_wait() {
        use std::io::{Error, ErrorKind};
        let log = Path::new("C:/Docs/game.log.txt");
        let missing = unreadable_log(log, &Error::from(ErrorKind::NotFound));
        assert!(missing.what.contains("game.log.txt"));
        let busy = unreadable_log(log, &Error::from(ErrorKind::WouldBlock));
        assert!(busy.recovery.contains("Wait"));
        let other = unreadable_log(log, &Error::from(ErrorKind::PermissionDenied));
        assert!(other.what.contains("could not be read"));
    }
}
