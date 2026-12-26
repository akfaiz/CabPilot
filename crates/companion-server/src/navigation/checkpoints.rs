//! Leading by the checkpoints a player put on the in-game map.
//!
//! The game's SDK does not tell them; the game's own saves do. Reading a save is
//! up to a [`CheckpointSource`], for this crate reads no game files.

use std::fmt;
use std::time::SystemTime;

use cabpilot_protocol::messages::{GameCheckpoints, MAX_VIAS, TelemetrySnapshot};
use map_route::SnapOptions;

use super::want::{Via, is_position};
use super::{DESTINATION_REACH_M, Navigator};

/// A checkpoint this close to the destination of the job is that destination.
const SAME_PLACE_M: f32 = 5.0;

/// The checkpoints ahead when the game was last saved.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCheckpoints {
    pub saved_at: SystemTime,
    /// In order, in game meters (x east, z south).
    pub points: Vec<[f64; 2]>,
}

/// Where the checkpoints of the in-game map come from.
pub trait CheckpointSource: Send + Sync + fmt::Debug {
    /// Whether devices may ask for them. While not, no save is read.
    fn is_on(&self) -> bool {
        true
    }

    /// Those in the newest save of the game and profile that `now` shows
    /// running. `None` when there is no such save, or it cannot be read. This
    /// may read files and wait, so call it off the async threads.
    fn checkpoints(&self, now: &TelemetrySnapshot) -> Option<SavedCheckpoints>;
}

/// No checkpoints anywhere.
#[derive(Debug, Default)]
pub struct NoCheckpoints;

impl CheckpointSource for NoCheckpoints {
    fn checkpoints(&self, _now: &TelemetrySnapshot) -> Option<SavedCheckpoints> {
        None
    }
}

impl Navigator {
    /// Lead by way of the checkpoints of `saved`, in their order, instead of the
    /// point and the stops chosen before. The last is the destination; where that
    /// is the job's, the job leads there. One that no road is near is left out,
    /// and so are those between the first stops and the last when there are more
    /// than a route can have. With none to take, the route stays as it is. `None`
    /// when the map has no route data. Takes effect at the next snapshot. This
    /// looks for roads, so call it off the async threads.
    pub fn lead_by(&self, saved: &SavedCheckpoints) -> Option<GameCheckpoints> {
        let router = self.state().router.clone()?;
        let near_road = SnapOptions::anywhere(DESTINATION_REACH_M);
        let mut points: Vec<[f64; 2]> = saved
            .points
            .iter()
            .copied()
            .filter(|&[x, z]| {
                is_position(x, z) && router.snap([x as f32, z as f32], near_road).is_some()
            })
            .collect();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let mut answer = GameCheckpoints {
            saved_ago_s: (saved.saved_at.elapsed()).map_or(0, |ago| ago.as_secs()),
            taken: 0,
            off_map: count(saved.points.len() - points.len()),
            left_out: 0,
        };
        let Some(last) = points.pop() else {
            return Some(answer);
        };
        answer.left_out = count(points.len().saturating_sub(MAX_VIAS));
        points.truncate(MAX_VIAS);
        answer.taken = count(points.len() + 1);

        let mut state = self.state();
        let job = state.job_destination(state.job.as_ref());
        let is_job = job.is_some_and(|([x, z], _)| {
            (last[0] as f32 - x).hypot(last[1] as f32 - z) <= SAME_PLACE_M
        });
        state.user = (!is_job).then_some((last, None));
        state.vias.clear();
        for [x, z] in points {
            state.last_via += 1;
            let id = state.last_via;
            state.vias.push(Via {
                id,
                point: [x as f32, z as f32],
                label: None,
                kind: None,
            });
        }
        Some(answer)
    }
}
