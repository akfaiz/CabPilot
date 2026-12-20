//! Short time phrases for the device list and the pairing countdown. Pure, so
//! the wording is tested without a window. The words come from the catalog.

use std::time::Duration;

use crate::i18n::Catalog;

/// "1:42" for a countdown. Rounds up, so the display reaches 0:00 only when the time is over.
pub fn countdown(remaining: Duration) -> String {
    let seconds = remaining.as_millis().div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// "just now", "5 minutes ago", "3 days ago". `then_ms` of 0 means never.
pub fn ago(now_ms: u64, then_ms: u64, text: &Catalog) -> Option<String> {
    if then_ms == 0 {
        return None;
    }
    let seconds = now_ms.saturating_sub(then_ms) / 1000;
    Some(match seconds {
        0..=59 => text.just_now.to_owned(),
        60..=3_599 => (text.minutes_ago)(seconds / 60),
        3_600..=86_399 => (text.hours_ago)(seconds / 3_600),
        86_400..=2_591_999 => (text.days_ago)(seconds / 86_400),
        _ => (text.months_ago)(seconds / 2_592_000),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    fn english() -> &'static Catalog {
        Language::English.text()
    }

    #[test]
    fn countdown_rounds_up_and_pads_seconds() {
        assert_eq!(countdown(Duration::from_secs(120)), "2:00");
        assert_eq!(countdown(Duration::from_millis(101_200)), "1:42");
        assert_eq!(countdown(Duration::from_millis(1)), "0:01");
        assert_eq!(countdown(Duration::ZERO), "0:00");
    }

    #[test]
    fn ago_picks_a_sensible_unit() {
        let now = 10_000_000_000;
        let t = english();
        assert_eq!(ago(now, 0, t), None);
        assert_eq!(ago(now, now - 5_000, t).unwrap(), "just now");
        assert_eq!(ago(now, now - 60_000, t).unwrap(), "1 minute ago");
        assert_eq!(ago(now, now - 5 * 60_000, t).unwrap(), "5 minutes ago");
        assert_eq!(ago(now, now - 3_600_000, t).unwrap(), "1 hour ago");
        assert_eq!(ago(now, now - 3 * 86_400_000, t).unwrap(), "3 days ago");
        assert_eq!(ago(now, now - 90 * 86_400_000, t).unwrap(), "3 months ago");
        // A clock that moved backwards never shows a negative age.
        assert_eq!(ago(now, now + 5_000, t).unwrap(), "just now");
    }
}
