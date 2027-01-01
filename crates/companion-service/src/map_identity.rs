//! Attach the identity of the observed game load to the telemetry stream.
//! The plugin's session marker in the log must match the IPC generation.
//! All filesystem work runs on a separate blocking worker, never on the
//! telemetry polling thread or the UI. An unavailable log is not an error for
//! the gauges; the identity simply stays unknown.
//!
//! The log and the files' metadata give what was loaded. Which of it belongs to
//! the map is inside the mods, and those are opened only by the map-build
//! process: it is asked once for every new load ([`MapIds`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cabpilot_protocol::builder::BuilderEvent;
use cabpilot_protocol::messages::{GameKind, GameStatus, ProfileRef, TelemetrySnapshot};
use scs_vfs::Game;
use scs_vfs::active_map::IdentityIssue;

use crate::map_build::{BuildProcess, ProcessEnd};
use crate::problem::MapIdentityProblem;
use companion_server::telemetry::TelemetryHub;
use tokio::sync::watch;

const POLL: Duration = Duration::from_secs(2);
/// Busy polls in a row during which the session's last proven identity still stands.
const MAX_BUSY_POLLS: u32 = 3;

/// How long a failure of the map-build process stands before it is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(15);

/// Which map a load of the game is, as the map-build process says. The last answer
/// is kept, so the process runs once per load and not at every poll.
#[derive(Debug)]
pub(crate) struct MapIds {
    process: Arc<dyn BuildProcess>,
    last: Mutex<Option<Answer>>,
}

#[derive(Debug)]
struct Answer {
    loaded_id: String,
    source_id: Result<String, String>,
    at: Instant,
}

impl MapIds {
    pub(crate) fn new(process: Arc<dyn BuildProcess>) -> Self {
        Self {
            process,
            last: Mutex::new(None),
        }
    }

    /// The source identity of what is loaded, `loaded_id`, as `log` tells it.
    fn source_id(
        &self,
        loaded_id: &str,
        log: &Path,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = last.as_ref().filter(|known| {
            known.loaded_id == loaded_id
                && (known.source_id.is_ok() || known.at.elapsed() < ASK_AGAIN)
        }) {
            return known.source_id.clone();
        }
        let source_id = self.ask(loaded_id, log, cancel);
        *last = Some(Answer {
            loaded_id: loaded_id.to_owned(),
            source_id: source_id.clone(),
            at: Instant::now(),
        });
        source_id
    }

    fn ask(&self, asked: &str, log: &Path, cancel: &AtomicBool) -> Result<String, String> {
        let mut found = None;
        let end = self.process.run(
            &["identity".into(), log.into()],
            &mut |line| {
                // An answer about another load is no answer: the game or a file changed meanwhile.
                if let Some(BuilderEvent::Identity {
                    loaded_id,
                    source_map_id,
                }) = BuilderEvent::from_line(line)
                    && loaded_id == asked
                {
                    found = Some(source_map_id);
                }
            },
            cancel,
        );
        match end {
            ProcessEnd::Finished => {
                found.ok_or_else(|| "the game's files changed while they were looked at".to_owned())
            }
            ProcessEnd::Canceled => Err("stopped".to_owned()),
            ProcessEnd::Failed(detail) | ProcessEnd::NotStarted(detail) => Err(detail),
        }
    }
}

/// Sets the flag when it is dropped, so that a map-build process does not outlive the service.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Match {
    game: Game,
    session: String,
    source_id: String,
    /// The profile the game log says was selected for these mods.
    profile: Option<ProfileRef>,
    checked_at: Instant,
}

pub(crate) fn game_of(kind: GameKind) -> Option<Game> {
    match kind {
        GameKind::Ets2 => Some(Game::Ets2),
        GameKind::Ats => Some(Game::Ats),
        GameKind::Unknown => None,
    }
}

fn eligible(s: &TelemetrySnapshot) -> bool {
    game_of(s.game).is_some()
        && matches!(s.game_status, GameStatus::Driving | GameStatus::Paused)
        && s.position.is_some()
}

fn tag(mut snapshot: TelemetrySnapshot, identity: Option<&Match>) -> TelemetrySnapshot {
    snapshot.source_map_id = identity
        .filter(|m| {
            eligible(&snapshot)
                && game_of(snapshot.game) == Some(m.game)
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
fn resolve(
    game: Game,
    log: &Path,
    session: &str,
    maps: &MapIds,
    cancel: &AtomicBool,
) -> Result<Match, MapIdentityProblem> {
    let checked_at = Instant::now();
    let text =
        scs_vfs::active_map::read_log(log).map_err(|error| unreadable_log(game, log, &error))?;
    let mut profile = None;
    let loaded_id = scs_vfs::active_map::active_map(&text, log, None)
        .and_then(|active| {
            profile = active.profile.as_ref().map(|p| ProfileRef {
                id: p.id.clone(),
                name: p.name.clone(),
            });
            active.live_loaded_id(session)
        })
        .map_err(|reason| {
            describe(
                scs_vfs::active_map::diagnose(&text, log, session)
                    .unwrap_or(IdentityIssue::Other(reason)),
            )
        })?;
    let source_id = maps
        .source_id(&loaded_id, log, cancel)
        .map_err(|detail| MapIdentityProblem::Unidentified { detail })?;
    Ok(Match {
        game,
        session: session.to_owned(),
        source_id,
        profile,
        checked_at,
    })
}

/// The identity to publish after a poll of `session`. The game writes its log while
/// it runs, so a read that collides with a write says nothing new: the last match of
/// the same session stands for a few polls. Every other failure drops it at once.
fn retain(
    old: Option<&Match>,
    result: &Result<Match, MapIdentityProblem>,
    session: &str,
    busy: &mut u32,
) -> Option<Match> {
    match result {
        Ok(found) => {
            *busy = 0;
            Some(found.clone())
        }
        Err(MapIdentityProblem::LogBusy) if *busy < MAX_BUSY_POLLS => {
            *busy += 1;
            old.filter(|m| m.session == session).map(|m| Match {
                checked_at: Instant::now(),
                ..m.clone()
            })
        }
        Err(_) => None,
    }
}

fn unreadable_log(game: Game, log: &Path, error: &std::io::Error) -> MapIdentityProblem {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => MapIdentityProblem::LogNotFound {
            game,
            path: log.to_path_buf(),
        },
        ErrorKind::WouldBlock | ErrorKind::Interrupted => MapIdentityProblem::LogBusy,
        _ => MapIdentityProblem::LogUnreadable {
            detail: error.to_string(),
        },
    }
}

fn describe(issue: IdentityIssue) -> MapIdentityProblem {
    match issue {
        IdentityIssue::PluginMissing => MapIdentityProblem::PluginMissing,
        IdentityIssue::OtherSession => MapIdentityProblem::OtherSession,
        IdentityIssue::NoMapLoaded => MapIdentityProblem::NoMapLoaded,
        IdentityIssue::UnsupportedMod { name, reason } => {
            MapIdentityProblem::UnsupportedMod { name, reason }
        }
        IdentityIssue::FilesChanged => MapIdentityProblem::FilesChanged,
        IdentityIssue::Other(detail) => MapIdentityProblem::Unidentified { detail },
    }
}

/// One worker polls the log only while there is a live pose. A second task
/// forwards each source snapshot, and republishes on identity change without
/// inventing a new frame sequence. Both stop with the service's runtime.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn spawn(
    runtime: &tokio::runtime::Runtime,
    input: Arc<TelemetryHub>,
    output: Arc<TelemetryHub>,
    logs: Vec<(Game, PathBuf)>,
    maps: MapIds,
    problem: crate::status::IdentityProblemSlot,
) {
    let (tx, mut rx) = watch::channel::<Option<Match>>(None);
    let poll_input = Arc::clone(&input);
    let poll_identity = tx.subscribe();
    let maps = Arc::new(maps);
    runtime.spawn(async move {
        // The task is dropped when the service's runtime stops.
        let stop = StopOnDrop(Arc::default());
        // A problem is shown only once two polls in a row agree on it, so the
        // moments while the game is still writing its log stay quiet.
        let mut previous: Option<MapIdentityProblem> = None;
        let mut busy = 0;
        loop {
            let snapshot = poll_input.current();
            // The log of the game that is running, if it is one whose log is known.
            let running = game_of(snapshot.game)
                .and_then(|game| logs.iter().find(|(of, _)| *of == game))
                .filter(|_| eligible(&snapshot))
                .cloned();
            let (result, found) = if let Some((game, log)) = running {
                let session = snapshot.session_id.clone();
                let asked = session.clone();
                let (maps, cancel) = (Arc::clone(&maps), Arc::clone(&stop.0));
                let resolving = move || resolve(game, &log, &asked, &maps, &cancel);
                match tokio::task::spawn_blocking(resolving).await {
                    Ok(resolved) => {
                        let old = poll_identity.borrow().clone();
                        let kept = retain(old.as_ref(), &resolved, &session, &mut busy);
                        // Nothing to tell the administrator while the identity stands.
                        let failed = resolved.err().filter(|_| kept.is_none());
                        (kept, failed)
                    }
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
        });
        let m = Match {
            game: Game::Ets2,
            session: "session".into(),
            source_id: "source".into(),
            profile: Some(ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            }),
            checked_at: Instant::now(),
        };
        assert_eq!(
            tag(frame.clone(), Some(&m)).source_map_id.as_deref(),
            Some("source")
        );
        assert_eq!(
            tag(frame.clone(), Some(&m)).profile.map(|p| p.name),
            Some("Alex".to_owned())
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
        assert_eq!(
            tag(frame.clone(), Some(&m)).source_map_id,
            None,
            "an ETS2 map is not ATS's"
        );
        let ats = Match {
            game: Game::Ats,
            ..m.clone()
        };
        assert_eq!(
            tag(frame, Some(&ats)).source_map_id.as_deref(),
            Some("source")
        );
    }

    /// Answers `identity` with what it holds, and counts how often it is asked.
    #[derive(Debug)]
    struct Tool {
        answer: Mutex<Option<(&'static str, &'static str)>>,
        asked: std::sync::atomic::AtomicUsize,
    }

    impl BuildProcess for Tool {
        fn run(
            &self,
            args: &[std::ffi::OsString],
            line: &mut dyn FnMut(&str),
            _: &AtomicBool,
        ) -> ProcessEnd {
            assert_eq!(args, ["identity", "game.log.txt"]);
            self.asked.fetch_add(1, Ordering::Relaxed);
            let Some((loaded_id, source_map_id)) = *self.answer.lock().unwrap() else {
                return ProcessEnd::Failed("no".into());
            };
            let event = BuilderEvent::Identity {
                loaded_id: loaded_id.into(),
                source_map_id: source_map_id.into(),
            };
            line("a line for a person");
            line(&event.to_line().unwrap());
            ProcessEnd::Finished
        }
    }

    #[test]
    fn the_tool_is_asked_once_for_each_load() {
        let tool = Arc::new(Tool {
            answer: Mutex::new(Some(("first", "map"))),
            asked: 0.into(),
        });
        let asked = || tool.asked.load(Ordering::Relaxed);
        let maps = MapIds::new(Arc::clone(&tool) as Arc<dyn BuildProcess>);
        let id = |loaded: &str| {
            maps.source_id(loaded, Path::new("game.log.txt"), &AtomicBool::default())
        };
        assert_eq!(id("first").as_deref(), Ok("map"));
        assert_eq!(id("first").as_deref(), Ok("map"));
        assert_eq!(asked(), 1);

        // An update of a sound mod is another load of the same map.
        *tool.answer.lock().unwrap() = Some(("second", "map"));
        assert_eq!(id("second").as_deref(), Ok("map"));
        assert_eq!(asked(), 2);

        // An answer about another load is not taken, and a failure is not asked about at every poll.
        assert!(id("third").is_err());
        assert!(id("third").is_err());
        assert_eq!(asked(), 3);
        *tool.answer.lock().unwrap() = None;
        assert_eq!(id("fourth"), Err("no".to_owned()));
    }

    #[test]
    fn a_busy_log_keeps_the_session_identity_only_for_a_while() {
        let old = Match {
            game: Game::Ets2,
            session: "session".into(),
            source_id: "source".into(),
            profile: None,
            checked_at: Instant::now(),
        };
        let busy_log = Err(MapIdentityProblem::LogBusy);
        let mut busy = 0;
        for _ in 0..MAX_BUSY_POLLS {
            let kept = retain(Some(&old), &busy_log, "session", &mut busy);
            assert_eq!(kept.map(|m| m.source_id).as_deref(), Some("source"));
        }
        assert_eq!(retain(Some(&old), &busy_log, "session", &mut busy), None);

        assert!(retain(Some(&old), &Ok(old.clone()), "session", &mut busy).is_some());
        assert_eq!(busy, 0, "a good read starts the count again");
        assert_eq!(retain(Some(&old), &busy_log, "other", &mut busy), None);
        let gone = Err(MapIdentityProblem::FilesChanged);
        assert_eq!(retain(Some(&old), &gone, "session", &mut busy), None);
    }

    #[test]
    fn a_missing_log_names_the_file_and_a_busy_log_says_to_wait() {
        use std::io::{Error, ErrorKind};
        let log = Path::new("C:/Docs/game.log.txt");
        assert_eq!(
            unreadable_log(Game::Ats, log, &Error::from(ErrorKind::NotFound)),
            MapIdentityProblem::LogNotFound {
                game: Game::Ats,
                path: log.to_path_buf()
            }
        );
        assert_eq!(
            unreadable_log(Game::Ats, log, &Error::from(ErrorKind::WouldBlock)),
            MapIdentityProblem::LogBusy
        );
        assert!(matches!(
            unreadable_log(Game::Ats, log, &Error::from(ErrorKind::PermissionDenied)),
            MapIdentityProblem::LogUnreadable { .. }
        ));
    }
}
