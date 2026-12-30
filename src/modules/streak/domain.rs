use std::collections::HashSet;

use serde::Serialize;
use thiserror::Error;

use crate::shared::utils::{bogota_day, days_before};

/// Days to look back. Almost nobody needs the second one, which is the longest that is counted.
pub const WINDOWS: [i64; 2] = [60, 1100];

#[derive(Debug, Error)]
pub enum StreakError {
    #[error("Solo puedes marcar el día de hoy.")]
    NotToday,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Streak {
    pub days: i64,
    /// Whether today is one of them. Without it, the streak lasts until midnight.
    pub today: bool,
}

impl Streak {
    /// The one that is alive on `today`, from the days with something `written`.
    pub fn count(written: &HashSet<&str>, today: &str) -> Self {
        let has_today = written.contains(today);
        let days = (i64::from(!has_today)..)
            .take_while(|ago| written.contains(days_before(today, *ago).as_str()))
            .count();
        Self {
            days: days as i64,
            today: has_today,
        }
    }
}

/// Only today, wherever the phone is: the days before are already what they were.
pub fn check_today(date: &str, now: i64) -> Result<(), StreakError> {
    let is_today = (bogota_day(now, -1)..=bogota_day(now, 1)).contains(&date.to_owned());
    is_today.then_some(()).ok_or(StreakError::NotToday)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_without_anything_ends_it_but_today_still_has_time() {
        let count = |days: &[&str]| {
            let Streak { days, today } =
                Streak::count(&days.iter().copied().collect(), "2026-03-01");
            (days, today)
        };
        assert_eq!(count(&[]), (0, false));
        assert_eq!(count(&["2026-03-01"]), (1, true));
        assert_eq!(count(&["2026-02-28", "2026-02-27"]), (2, false));
        assert_eq!(count(&["2026-03-01", "2026-02-27"]), (1, true));
    }
}
