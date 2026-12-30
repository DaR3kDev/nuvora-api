use serde::Serialize;
use thiserror::Error;

use crate::modules::transactions::domain::What;
use crate::shared::utils::bogota_day;
use crate::shared::utils::repeat::next_date;

#[derive(Debug, Error, PartialEq)]
pub enum RecurringError {
    #[error("Ese movimiento ya no existe.")]
    NotFound,
    #[error("Elige una fecha desde hoy en adelante.")]
    InThePast,
}

#[derive(Debug, Serialize)]
pub struct Recurring {
    #[serde(flatten)]
    pub what: What,
    /// The next one to record. It is not compared: it may have moved on already.
    #[serde(skip)]
    pub date: String,
    pub frequency: &'static str,
    /// Paused ones record nothing, and do not catch up later.
    pub active: bool,
}

/// How one that is saved goes.
pub struct Current {
    pub account_id: String,
    pub frequency: String,
    pub active: bool,
    pub start: String,
    pub next: String,
}

impl Recurring {
    /// A date in the past would fill months that the user may have recorded by hand.
    pub fn check_future(&self, now: i64) -> Result<(), RecurringError> {
        // The phone can be some hours behind Colombia.
        if self.date < bogota_day(now, -1) {
            return Err(RecurringError::InThePast);
        }
        Ok(())
    }

    /// Where it starts to count from now on, and the next one.
    pub fn dates_after(
        &self,
        current: Current,
        now: i64,
    ) -> Result<(String, String), RecurringError> {
        let Current {
            mut start,
            mut next,
            ..
        } = current;
        if self.date != next {
            self.check_future(now)?;
            start.clone_from(&self.date);
            next.clone_from(&self.date);
        } else if self.frequency != current.frequency {
            start.clone_from(&self.date);
        }
        // What was due while it was paused is not recorded.
        if !current.active && next < bogota_day(now, 0) {
            next = next_date(&start, self.frequency, &bogota_day(now, -1)).unwrap_or(next);
        }
        Ok((start, next))
    }
}

/// One with something to record.
pub struct Rule {
    pub id: String,
    pub r#type: String,
    pub amount: i64,
    pub account_id: String,
    pub frequency: String,
    pub start: String,
    pub next: String,
}

impl Rule {
    /// The days up to `today` that nobody has recorded, and the one that comes after them.
    /// Nothing if a date of the rule is damaged.
    pub fn due(&self, today: &str) -> Option<(Vec<String>, String)> {
        let (mut days, mut date) = (vec![], self.next.clone());
        while date.as_str() <= today {
            let next = next_date(&self.start, &self.frequency, &date)?;
            days.push(std::mem::replace(&mut date, next));
        }
        Some((days, date))
    }

    /// The id of what it records on a day: the same one every time.
    pub fn movement_id(&self, day: &str) -> String {
        format!("{}_{day}", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_catches_up_with_all_its_days() {
        let rule = Rule {
            id: "r".into(),
            r#type: "expense".into(),
            amount: 1,
            account_id: "a".into(),
            frequency: "monthly".into(),
            start: "2025-10-31".into(),
            next: "2025-11-30".into(),
        };
        let (days, next) = rule.due("2025-12-31").unwrap();
        assert_eq!(days, ["2025-11-30", "2025-12-31"]);
        assert_eq!(next, "2026-01-31");
        assert_eq!(rule.due("2025-11-29").unwrap().0.len(), 0);
        assert_eq!(rule.movement_id("2025-11-30"), "r_2025-11-30");
    }

    /// 2025-12-29 in Colombia.
    const NOW: i64 = 1_767_000_000_000;

    /// What a monthly one from the 31 of October, waiting for `next`, becomes.
    fn changed(
        next: &str,
        was_active: bool,
        date: &str,
        frequency: &'static str,
    ) -> Result<(String, String), RecurringError> {
        let current = Current {
            account_id: "a".into(),
            frequency: "monthly".into(),
            active: was_active,
            start: "2025-10-31".into(),
            next: next.into(),
        };
        let what = What {
            r#type: "expense",
            amount: 1,
            category_id: "c".into(),
            account_id: "a".into(),
            note: String::new(),
        };
        let wanted = Recurring {
            what,
            date: date.into(),
            frequency,
            active: true,
        };
        wanted.dates_after(current, NOW)
    }

    fn dates(start: &str, next: &str) -> Result<(String, String), RecurringError> {
        Ok((start.into(), next.into()))
    }

    #[test]
    fn changing_something_else_keeps_the_end_of_the_month() {
        // If it began again on the 28 of February, it would forget the 31.
        let february = "2026-02-28";
        assert_eq!(
            changed(february, true, february, "monthly"),
            dates("2025-10-31", february)
        );
        // Another frequency or another date do begin again.
        assert_eq!(
            changed(february, true, february, "weekly"),
            dates(february, february)
        );
        assert_eq!(
            changed(february, true, "2026-01-10", "monthly"),
            dates("2026-01-10", "2026-01-10")
        );
    }

    #[test]
    fn a_new_date_is_not_in_the_past() {
        let next = "2026-01-31";
        let past = changed(next, true, "2025-12-27", "monthly");
        assert_eq!(past, Err(RecurringError::InThePast));
        // The phone can still be in the day before.
        assert!(changed(next, true, "2025-12-28", "monthly").is_ok());
    }

    #[test]
    fn one_that_was_paused_goes_on_from_today() {
        let missed = "2025-11-30";
        assert_eq!(
            changed(missed, false, missed, "monthly"),
            dates("2025-10-31", "2025-12-31")
        );
        // It was not paused: what is due is still recorded.
        assert_eq!(
            changed(missed, true, missed, "monthly"),
            dates("2025-10-31", missed)
        );
    }

    #[test]
    fn a_damaged_rule_records_nothing() {
        let rule = Rule {
            id: "r".into(),
            r#type: "expense".into(),
            amount: 1,
            account_id: "a".into(),
            frequency: "monthly".into(),
            start: "nada".into(),
            next: "2025-11-30".into(),
        };
        assert!(rule.due("2025-12-31").is_none());
    }
}
