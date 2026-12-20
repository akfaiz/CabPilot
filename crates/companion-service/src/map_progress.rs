//! How far a map build is, in percent, from the lines the tool prints. The
//! tool has no total to report, so each step it announces is worth a fixed
//! share, and the tiling step (the longest) is split over its zoom levels, the
//! higher ones weighing more because they hold more tiles. The numbers are
//! estimates from timing real builds; the bar only has to move forward and end
//! at the end.

/// Where a build is after each announced step, in percent.
const MOUNTED: u8 = 8;
const LIBRARY_LOADED: u8 = 16;
const SECTORS_READ: u8 = 50;
const LINES_COLLECTED: u8 = 58;
/// The tiling step runs from here to [`TILED`], over the zoom levels.
const TILING_START: u8 = 60;
const TILED: u8 = 94;
const WRITTEN: u8 = 96;

/// Turns the tool's output lines into a percentage that never goes back.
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

    /// Reads one line of the tool's output; returns the new percentage if it
    /// moved.
    pub fn line(&mut self, line: &str) -> Option<u8> {
        let target = if line.starts_with("mounted ") {
            MOUNTED
        } else if line.starts_with("library loaded") {
            LIBRARY_LOADED
        } else if line.contains(" sectors read") {
            SECTORS_READ
        } else if line.contains(" road lines (") {
            LINES_COLLECTED
        } else if line.contains("polylines") {
            self.zooms = zoom_range(line);
            TILING_START
        } else if let Some(zoom) = finished_zoom(line) {
            self.after_zoom(zoom)
        } else if line.starts_with("wrote ") {
            WRITTEN
        } else {
            return None;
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

/// `zoom 6 to 14` in the line that opens the tiling step.
fn zoom_range(line: &str) -> Option<(u8, u8)> {
    let rest = line.split("zoom ").nth(1)?;
    let mut numbers = rest
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let first = numbers.next()?.parse().ok()?;
    let last = numbers.next()?.parse().ok()?;
    (first <= last && last <= 30).then_some((first, last))
}

/// `  zoom  9:   1234 tiles  (3.2 s)`: the level that has just been built.
fn finished_zoom(line: &str) -> Option<u8> {
    let rest = line.strip_prefix("  zoom")?;
    rest.split(':').next()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(lines: &[&str]) -> Vec<u8> {
        let mut tracker = ProgressTracker::new();
        lines.iter().filter_map(|l| tracker.line(l)).collect()
    }

    #[test]
    fn the_announced_steps_move_the_bar_forward() {
        let seen = feed(&[
            "mounted 118 game archives and 11 mods",
            "library loaded",
            "74580 sectors read (0 skipped), 257936 roads, 74580 prefabs",
            "123 road lines (124 before --bounds), 5 city labels",
            "5 polylines, 3 filled areas; zoom 6 to 14, extent 4096",
            "  zoom  6:      1 tiles  (0.1 s)",
            "wrote map.pmtiles",
        ]);
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
        assert_eq!(seen[0], MOUNTED);
        assert_eq!(*seen.last().unwrap(), WRITTEN);
    }

    #[test]
    fn the_zoom_levels_split_the_tiling_step_and_the_last_one_ends_it() {
        let mut tracker = ProgressTracker::new();
        tracker.line("5 polylines; zoom 6 to 14, extent 4096");
        assert_eq!(tracker.percent(), TILING_START);
        let mut last = TILING_START;
        for zoom in 6..=14 {
            tracker.line(&format!("  zoom {zoom:>2}: 10 tiles  (1.0 s)"));
            // The first levels are worth under a percent each.
            assert!(tracker.percent() >= last, "zoom {zoom}");
            if zoom >= 8 {
                assert!(tracker.percent() > last, "zoom {zoom}");
            }
            last = tracker.percent();
        }
        assert_eq!(tracker.percent(), TILED);
        // The highest level weighs the most.
        let mut t = ProgressTracker::new();
        t.line("x polylines; zoom 6 to 14, extent 4096");
        t.line("  zoom  6: 1 tiles  (0.1 s)");
        let first = t.percent() - TILING_START;
        assert!(first <= (TILED - TILING_START) / 9, "{first}");
    }

    #[test]
    fn the_bar_never_goes_back_and_unknown_lines_are_ignored() {
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.line("wrote x.pmtiles"), Some(WRITTEN));
        assert_eq!(tracker.line("mounted 1 game archives and 0 mods"), None);
        assert_eq!(tracker.line("no logo for 3 companies"), None);
        assert_eq!(tracker.percent(), WRITTEN);
        // A zoom line before the range is known does nothing.
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.line("  zoom  6: 1 tiles  (0.1 s)"), None);
        assert_eq!(tracker.percent(), 0);
    }

    #[test]
    fn a_zoom_range_must_make_sense() {
        assert_eq!(zoom_range("a; zoom 6 to 14, extent 4096"), Some((6, 14)));
        assert_eq!(zoom_range("a; zoom 14 to 6"), None);
        assert_eq!(zoom_range("a; zoom 6 to 99"), None);
        assert_eq!(zoom_range("nothing"), None);
        assert_eq!(finished_zoom("  zoom 12: 5 tiles"), Some(12));
        assert_eq!(finished_zoom("zoom 12: 5 tiles"), None);
    }
}
