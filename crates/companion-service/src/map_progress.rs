//! How far a map build is, in percent, from the steps the tool announces
//! ([`BuilderEvent`]). The tool has no total to report, so each step is worth a
//! fixed share, and the tiling step (the longest) is split over its zoom levels,
//! the higher ones weighing more because they hold more tiles. The numbers are
//! estimates from timing real builds; the bar only has to move forward and end
//! at the end.

use cabpilot_protocol::builder::BuilderEvent;

/// Where a build is after each announced step, in percent.
const MOUNTED: u8 = 8;
const LIBRARY_LOADED: u8 = 16;
const SECTORS_READ: u8 = 50;
const LINES_COLLECTED: u8 = 58;
/// The tiling step runs from here to [`TILED`], over the zoom levels.
const TILING_START: u8 = 60;
const TILED: u8 = 94;
const WRITTEN: u8 = 96;

/// Turns the tool's steps into a percentage that never goes back.
#[derive(Clone, Debug, Default)]
pub struct ProgressTracker {
    percent: u8,
    /// The zoom levels being built (first, last), once the tool says so.
    zooms: Option<(u8, u8)>,
}

impl ProgressTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// The percentage so far.
    pub fn percent(&self) -> u8 {
        self.percent
    }

    /// Takes one step the tool announced; returns the new percentage if it
    /// moved.
    pub fn event(&mut self, event: &BuilderEvent) -> Option<u8> {
        let target = match event {
            BuilderEvent::Mounted => MOUNTED,
            BuilderEvent::LibraryLoaded => LIBRARY_LOADED,
            BuilderEvent::SectorsRead => SECTORS_READ,
            BuilderEvent::LinesCollected => LINES_COLLECTED,
            BuilderEvent::TilingStarted { first, last } => {
                self.zooms = (first <= last && *last <= 30).then_some((*first, *last));
                TILING_START
            }
            BuilderEvent::ZoomBuilt { zoom } => self.after_zoom(*zoom),
            BuilderEvent::PackageWritten => WRITTEN,
            BuilderEvent::Profile(_) | BuilderEvent::Checkpoints { .. } => return None,
        };
        if target > self.percent {
            self.percent = target;
            Some(target)
        } else {
            None
        }
    }

    /// The percentage once zoom level `zoom` is built: the share of the tiling
    /// step's weight (1 for the first level, 2 for the next, and so on) done.
    fn after_zoom(&self, zoom: u8) -> u8 {
        let Some((first, last)) = self.zooms else {
            return self.percent;
        };
        if zoom < first || zoom > last {
            return self.percent;
        }
        let weight = |z: u8| u32::from(z - first) + 1;
        let total: u32 = (first..=last).map(weight).sum();
        let done: u32 = (first..=zoom).map(weight).sum();
        let span = u32::from(TILED - TILING_START);
        TILING_START + u8::try_from(span * done / total).unwrap_or(span as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiling() -> BuilderEvent {
        BuilderEvent::TilingStarted { first: 6, last: 14 }
    }

    fn zoom(zoom: u8) -> BuilderEvent {
        BuilderEvent::ZoomBuilt { zoom }
    }

    #[test]
    fn the_announced_steps_move_the_bar_forward() {
        let mut tracker = ProgressTracker::new();
        let seen: Vec<u8> = [
            BuilderEvent::Mounted,
            BuilderEvent::LibraryLoaded,
            BuilderEvent::SectorsRead,
            BuilderEvent::LinesCollected,
            tiling(),
            zoom(6),
            BuilderEvent::PackageWritten,
        ]
        .iter()
        .filter_map(|event| tracker.event(event))
        .collect();
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
        assert_eq!(seen[0], MOUNTED);
        assert_eq!(*seen.last().unwrap(), WRITTEN);
    }

    #[test]
    fn the_zoom_levels_split_the_tiling_step_and_the_last_one_ends_it() {
        let mut tracker = ProgressTracker::new();
        tracker.event(&tiling());
        assert_eq!(tracker.percent(), TILING_START);
        let mut last = TILING_START;
        for level in 6..=14 {
            tracker.event(&zoom(level));
            // The first levels are worth under a percent each.
            assert!(tracker.percent() >= last, "zoom {level}");
            if level >= 8 {
                assert!(tracker.percent() > last, "zoom {level}");
            }
            last = tracker.percent();
        }
        assert_eq!(tracker.percent(), TILED);
        // The highest level weighs the most.
        let mut t = ProgressTracker::new();
        t.event(&tiling());
        t.event(&zoom(6));
        let first = t.percent() - TILING_START;
        assert!(first <= (TILED - TILING_START) / 9, "{first}");
    }

    #[test]
    fn the_bar_never_goes_back_and_a_zoom_out_of_range_does_nothing() {
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.event(&BuilderEvent::PackageWritten), Some(WRITTEN));
        assert_eq!(tracker.event(&BuilderEvent::Mounted), None);
        assert_eq!(tracker.percent(), WRITTEN);
        // A zoom before the range is known, or a range that makes no sense.
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.event(&zoom(6)), None);
        tracker.event(&BuilderEvent::TilingStarted { first: 14, last: 6 });
        assert_eq!(tracker.event(&zoom(10)), None);
        assert_eq!(tracker.percent(), TILING_START);
    }
}
