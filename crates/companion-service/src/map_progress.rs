//! How far a map build is, in percent, from the steps the tool announces
//! ([`BuilderEvent`]). The tool has no total to report, so each step is worth
//! about the share of the time it takes, and what is left out of the map is worth
//! nothing. The numbers are estimates from timing real builds: mods and the PC
//! change them, but the bar moves forward all along and ends at the end.

use cabpilot_protocol::builder::{BuilderEvent, MapPart};

/// What each step is worth, between the shares of the time it took in ETS2 and in ATS with
/// a large background map. The zoom levels come on top ([`ZOOMS`]).
const STEPS: [(BuilderEvent, u32); 10] = [
    (BuilderEvent::Mounted, 1),
    (BuilderEvent::LibraryLoaded, 1),
    (BuilderEvent::SectorsRead, 6),
    (BuilderEvent::RoadsCollected, 7),
    (BuilderEvent::GraphBuilt, 9),
    (BuilderEvent::LandDrawn, 14),
    (BuilderEvent::GroundRead, 7),
    (BuilderEvent::LinesCollected, 1),
    (BuilderEvent::WaterDrawn, 7),
    (BuilderEvent::ShadingDrawn, 13),
];
/// Getting ready to cut tiles, which ends with [`BuilderEvent::TilingStarted`].
const TILING_STARTED: u32 = 5;
/// All the zoom levels together, and how much more they are worth with the colors for
/// height and with the shading: both are drawn or cut anew for the levels.
const ZOOMS: u32 = 13;
const ZOOMS_WITH: [(MapPart, u32); 2] = [(MapPart::Elevation, 8), (MapPart::Shading, 8)];

/// The bar once the package is written; the rest is for checking and moving it.
const WRITTEN: u8 = 98;

/// What a step is worth in a map without these parts.
fn weight(event: &BuilderEvent, weight: u32, without: &[MapPart]) -> u32 {
    let needed_for: &[MapPart] = match event {
        BuilderEvent::GroundRead => &[MapPart::Shading, MapPart::Water, MapPart::Elevation],
        BuilderEvent::WaterDrawn => &[MapPart::Water],
        BuilderEvent::ShadingDrawn => &[MapPart::Shading],
        _ => return weight,
    };
    if needed_for.iter().all(|part| without.contains(part)) {
        0
    } else {
        weight
    }
}

/// How long a zoom level takes against the others: there are more tiles in the higher ones,
/// but up to 11 the ground is worked out again for each.
fn zoom_weight(zoom: u8) -> u32 {
    match zoom {
        0..=7 => 1,
        8 => 3,
        9 => 7,
        10 => 8,
        11 => 14,
        12 => 5,
        13 => 8,
        _ => 26,
    }
}

/// Turns the tool's steps into a percentage that never goes back.
#[derive(Clone, Debug)]
pub struct ProgressTracker {
    percent: u8,
    /// What each of [`STEPS`] is worth in this build; 0 once it is done.
    ahead: [u32; STEPS.len()],
    /// What all the zoom levels are worth in this build.
    zooms_worth: u32,
    total: u32,
    done: u32,
    /// The zoom levels being built (first, last), once the tool says so.
    zooms: Option<(u8, u8)>,
    /// What the zoom levels built so far are worth.
    zooms_done: u32,
}

impl ProgressTracker {
    /// For a map without these parts.
    pub fn new(without: &[MapPart]) -> Self {
        let ahead = STEPS.map(|(event, worth)| weight(&event, worth, without));
        let more = ZOOMS_WITH
            .iter()
            .filter(|(part, _)| !without.contains(part));
        let zooms_worth = ZOOMS + more.map(|(_, worth)| worth).sum::<u32>();
        Self {
            percent: 0,
            total: ahead.iter().sum::<u32>() + TILING_STARTED + zooms_worth,
            ahead,
            zooms_worth,
            done: 0,
            zooms: None,
            zooms_done: 0,
        }
    }

    /// The percentage so far.
    pub fn percent(&self) -> u8 {
        self.percent
    }

    /// Takes one step the tool announced; returns the new percentage if it
    /// moved.
    pub fn event(&mut self, event: &BuilderEvent) -> Option<u8> {
        match event {
            BuilderEvent::TilingStarted { first, last } => {
                if self.zooms.is_none() && first <= last && *last <= 30 {
                    self.zooms = Some((*first, *last));
                    self.done += TILING_STARTED;
                }
            }
            BuilderEvent::ZoomBuilt { zoom } => self.zooms_done = self.after_zoom(*zoom),
            _ => {
                if let Some(step) = STEPS.iter().position(|(known, _)| known == event) {
                    self.done += std::mem::take(&mut self.ahead[step]);
                }
            }
        }
        let target = if *event == BuilderEvent::PackageWritten {
            WRITTEN
        } else {
            let share = (self.done + self.zooms_done) * u32::from(WRITTEN) / self.total;
            u8::try_from(share).unwrap_or(WRITTEN)
        };
        (target > self.percent).then(|| {
            self.percent = target;
            target
        })
    }

    /// What the zoom levels are worth once level `zoom` is built.
    fn after_zoom(&self, zoom: u8) -> u32 {
        let Some((first, last)) = self
            .zooms
            .filter(|(first, last)| (first..=last).contains(&&zoom))
        else {
            return self.zooms_done;
        };
        let total: u32 = (first..=last).map(zoom_weight).sum();
        let done: u32 = (first..=zoom).map(zoom_weight).sum();
        (self.zooms_worth * done / total).max(self.zooms_done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiling() -> BuilderEvent {
        BuilderEvent::TilingStarted { first: 4, last: 14 }
    }

    fn zoom(zoom: u8) -> BuilderEvent {
        BuilderEvent::ZoomBuilt { zoom }
    }

    /// Everything a build says, in order.
    fn build() -> Vec<BuilderEvent> {
        let mut events: Vec<BuilderEvent> = STEPS.map(|(event, _)| event).to_vec();
        let water = events.len() - 2;
        events.insert(water, tiling());
        events.extend((4..=14).map(zoom));
        events.push(BuilderEvent::PackageWritten);
        events
    }

    /// The bar after each of the events.
    fn bar(events: &[BuilderEvent], without: &[MapPart]) -> Vec<u8> {
        let mut tracker = ProgressTracker::new(without);
        (events.iter())
            .map(|event| {
                tracker.event(event);
                tracker.percent()
            })
            .collect()
    }

    #[test]
    fn a_build_moves_the_bar_to_the_end_in_steps_and_never_back() {
        for without in [&[][..], &[MapPart::Shading], &MapPart::ALL] {
            let seen = bar(&build(), without);
            assert!(seen.is_sorted(), "{seen:?}");
            assert!(seen[0] <= 2, "{seen:?}");
            // The last zoom level is the end but for the writing.
            assert_eq!(seen[seen.len() - 2..], [WRITTEN; 2], "{seen:?}");
            // With little in the map, the land alone is a good part of the time.
            let longest = seen.windows(2).map(|w| w[1] - w[0]).max();
            assert!(longest.is_some_and(|step| step <= 25), "{seen:?}");
        }
    }

    #[test]
    fn what_is_left_out_of_the_map_does_not_move_the_bar() {
        let mut tracker = ProgressTracker::new(&MapPart::ALL);
        for event in [
            BuilderEvent::GroundRead,
            BuilderEvent::WaterDrawn,
            BuilderEvent::ShadingDrawn,
        ] {
            assert_eq!(tracker.event(&event), None);
        }
        // The ground is read for any one of the parts that need it.
        let mut tracker = ProgressTracker::new(&[MapPart::Shading, MapPart::Water]);
        assert!(tracker.event(&BuilderEvent::GroundRead).is_some());
    }

    #[test]
    fn steps_that_run_side_by_side_count_the_same_in_any_order() {
        let mut other = build();
        other.swap(4, 6);
        assert_ne!(other, build());
        assert_eq!(bar(&other, &[])[6..], bar(&build(), &[])[6..]);
    }

    #[test]
    fn a_step_said_twice_counts_once_and_a_zoom_out_of_range_does_nothing() {
        let mut tracker = ProgressTracker::new(&[]);
        assert!(tracker.event(&BuilderEvent::SectorsRead).is_some());
        assert_eq!(tracker.event(&BuilderEvent::SectorsRead), None);
        // A zoom before the range is known, or a range that makes no sense.
        assert_eq!(tracker.event(&zoom(6)), None);
        tracker.event(&BuilderEvent::TilingStarted { first: 14, last: 6 });
        assert_eq!(tracker.event(&zoom(10)), None);
        tracker.event(&tiling());
        assert_eq!(tracker.event(&zoom(15)), None);
        // The end is the end, whatever was not said before it.
        assert_eq!(tracker.event(&BuilderEvent::PackageWritten), Some(WRITTEN));
        assert_eq!(tracker.event(&BuilderEvent::Mounted), None);
        assert_eq!(tracker.percent(), WRITTEN);
    }
}
