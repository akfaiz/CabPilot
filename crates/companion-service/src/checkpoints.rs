//! The checkpoints a player put on the in-game map, from the game's saves. A save is untrusted, so the `map-build`
//! tool reads it in its own process (`map-build checkpoints`), when a device asks.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use cabpilot_protocol::builder::BuilderEvent;
use cabpilot_protocol::messages::TelemetrySnapshot;
use companion_server::navigation::{CheckpointSource, SavedCheckpoints};
use companion_server::switch::KeptSwitch;

use crate::map_build::{BuildProcess, ProcessEnd};
use crate::map_identity::game_of;
use crate::profiles::GameSource;

/// The saves of the games on this PC.
#[derive(Debug)]
pub(crate) struct GameSaves {
    games: Vec<GameSource>,
    process: Arc<dyn BuildProcess>,
    /// Whether devices may ask for them.
    pub(crate) switch: KeptSwitch,
}

impl GameSaves {
    pub(crate) fn new(
        games: Vec<GameSource>,
        process: Arc<dyn BuildProcess>,
        switch: KeptSwitch,
    ) -> Self {
        Self {
            games,
            process,
            switch,
        }
    }
}

impl CheckpointSource for GameSaves {
    fn is_on(&self) -> bool {
        self.switch.is_on()
    }

    fn checkpoints(&self, now: &TelemetrySnapshot) -> Option<SavedCheckpoints> {
        let game = game_of(now.game)?;
        let source = self.games.iter().find(|source| source.game == game)?;
        let profile = now.profile.as_ref()?;
        let mut found = None;
        let end = self.process.run(
            &source.checkpoint_arguments(&profile.id),
            &mut |line| {
                if let Some(BuilderEvent::Checkpoints { saved_ms, points }) =
                    BuilderEvent::from_line(line)
                {
                    found = UNIX_EPOCH
                        .checked_add(Duration::from_millis(saved_ms))
                        .map(|saved_at| SavedCheckpoints { saved_at, points });
                }
            },
            &AtomicBool::new(false),
        );
        found.filter(|_| end == ProcessEnd::Finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::sync::Mutex;

    use cabpilot_protocol::messages::{GameKind, ProfileRef};
    use companion_server::telemetry::disconnected_snapshot;
    use scs_vfs::Game;

    #[derive(Debug, Default)]
    struct Tool {
        fails: bool,
        asked: Mutex<Vec<OsString>>,
    }

    impl BuildProcess for Tool {
        fn run(
            &self,
            args: &[OsString],
            line: &mut dyn FnMut(&str),
            _cancel: &AtomicBool,
        ) -> ProcessEnd {
            *self.asked.lock().unwrap() = args.to_vec();
            if self.fails {
                return ProcessEnd::Failed("the save is cut short".into());
            }
            line("a line for a person");
            line(
                &BuilderEvent::Checkpoints {
                    saved_ms: 9_000,
                    points: vec![[1.5, -2.0]],
                }
                .to_line()
                .unwrap(),
            );
            ProcessEnd::Finished
        }
    }

    #[test]
    fn the_tool_is_asked_for_the_profile_that_runs() {
        let saves = |tool: &Arc<Tool>| {
            let source = GameSource {
                game: Game::Ets2,
                user_dir: "no-such-folder".into(),
                game_dir: None,
                profile_roots: Vec::new(),
            };
            GameSaves::new(
                vec![source],
                Arc::clone(tool) as _,
                KeptSwitch::open("no-such-folder/checkpoints.json"),
            )
        };
        let mut now = disconnected_snapshot(1);
        let tool = Arc::new(Tool::default());
        assert_eq!(saves(&tool).checkpoints(&now), None, "no game runs");
        now.game = GameKind::Ets2;
        assert_eq!(saves(&tool).checkpoints(&now), None, "nobody plays");
        now.profile = Some(ProfileRef {
            id: "416C6578".into(),
            name: "Alex".into(),
        });
        assert!(tool.asked.lock().unwrap().is_empty());
        let found = saves(&tool).checkpoints(&now).unwrap();
        assert_eq!(found.points, [[1.5, -2.0]]);
        assert_eq!(found.saved_at, UNIX_EPOCH + Duration::from_secs(9));
        let asked = tool.asked.lock().unwrap().clone();
        assert_eq!(asked[..3], ["checkpoints", "--profile", "416C6578"]);
        assert_eq!(asked[3], "--root");
        now.game = GameKind::Ats;
        assert_eq!(saves(&tool).checkpoints(&now), None, "another game");
        now.game = GameKind::Ets2;
        let broken = Arc::new(Tool {
            fails: true,
            ..Tool::default()
        });
        assert_eq!(saves(&broken).checkpoints(&now), None);
    }
}
