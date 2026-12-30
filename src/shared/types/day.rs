//! Days of the calendar, without hours or time zones.

pub(crate) fn last_day(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Day {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

impl Day {
    /// Only YYYY-MM-DD, of this century, and only if it exists.
    pub fn read(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let year = digits(bytes, 0, 4)?;
        let month = digits(bytes, 5, 7)?;
        let day = digits(bytes, 8, 10)?;
        ((2000..=2099).contains(&year)
            && (1..=12).contains(&month)
            && (1..=last_day(year, month)).contains(&day))
        .then_some(Self { year, month, day })
    }

    /// The day of a month, or its last one when it is shorter. `month` can go over the year.
    pub fn in_month(year: i64, month: i64, day: i64) -> Self {
        let all = year * 12 + month - 1;
        let (year, month) = (all.div_euclid(12), all.rem_euclid(12) + 1);
        Self {
            year,
            month,
            day: day.min(last_day(year, month)),
        }
    }

    /// Counted from the first of January of year 0.
    pub fn number(self) -> i64 {
        let before = self.year - 1;
        let leaps = before / 4 - before / 100 + before / 400;
        let months: i64 = (1..self.month)
            .map(|month| last_day(self.year, month))
            .sum();
        self.year * 365 + leaps + months + self.day
    }

    /// Up to a month later.
    pub fn plus(self, days: i64) -> Self {
        let left = last_day(self.year, self.month) - self.day;
        if days <= left {
            Self {
                day: self.day + days,
                ..self
            }
        } else {
            Self::in_month(self.year, self.month + 1, days - left)
        }
    }

    pub fn minus(mut self, mut days: i64) -> Self {
        while days >= self.day {
            days -= self.day;
            self = Self::in_month(self.year, self.month - 1, 31);
        }
        Self {
            day: self.day - days,
            ..self
        }
    }

    pub fn write(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn before(self) -> Self {
        if self.day > 1 {
            return Self {
                day: self.day - 1,
                ..self
            };
        }
        let (year, month) = if self.month > 1 {
            (self.year, self.month - 1)
        } else {
            (self.year - 1, 12)
        };
        Self {
            year,
            month,
            day: last_day(year, month),
        }
    }
}

pub(crate) fn digits(bytes: &[u8], from: usize, to: usize) -> Option<i64> {
    bytes[from..to].iter().try_fold(0, |number, one| {
        one.is_ascii_digit()
            .then(|| number * 10 + i64::from(one - b'0'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_same_forwards_and_backwards() {
        let first = Day::read("2023-11-30").unwrap();
        let mut today = first;
        // Over a leap year and one that is not.
        for days in 1..=800 {
            let yesterday = today;
            today = yesterday.plus(1);
            assert_eq!(today.number() - first.number(), days, "{}", today.write());
            assert_eq!(today.before().write(), yesterday.write());
            assert_eq!(today.minus(days).write(), first.write());
        }
        assert_eq!(today.write(), "2026-02-07");
    }

    #[test]
    fn a_month_can_go_over_the_year() {
        for (month, expected) in [
            (0, "2023-12-31"),
            (2, "2024-02-29"),
            (13, "2025-01-31"),
            (-10, "2023-02-28"),
        ] {
            assert_eq!(Day::in_month(2024, month, 31).write(), expected);
        }
    }
}
