use std::fmt;

use super::day::{Day, digits, last_day};

/// Written YYYY-MM, and YYYY-MM~DD for who starts it on another day, such as payday.
#[derive(Clone, Copy)]
pub struct Month {
    year: i64,
    number: i64,
    start: i64,
}

impl Month {
    /// Only of this century.
    pub fn read(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if !matches!(bytes.len(), 7 | 10) || bytes[4] != b'-' {
            return None;
        }
        let (year, number) = (digits(bytes, 0, 4)?, digits(bytes, 5, 7)?);
        let start = match bytes.len() {
            10 if bytes[7] == b'~' => digits(bytes, 8, 10).filter(|day| (2..=31).contains(day))?,
            10 => return None,
            _ => 1,
        };
        ((2000..=2099).contains(&year) && (1..=12).contains(&number)).then_some(Self {
            year,
            number,
            start,
        })
    }

    pub fn shift(self, months: i64) -> Self {
        let all = self.year * 12 + self.number - 1 + months;
        Self {
            year: all.div_euclid(12),
            number: all.rem_euclid(12) + 1,
            ..self
        }
    }

    /// Paid from the 16 on, the money is for the month that comes: it takes the name of that one.
    fn first_day(self) -> Day {
        let Self {
            year,
            number: month,
            ..
        } = if self.start > 15 {
            self.shift(-1)
        } else {
            self
        };
        Day {
            year,
            month,
            day: self.start.min(last_day(year, month)),
        }
    }

    /// First and last day.
    pub fn range(self) -> [String; 2] {
        [
            self.first_day().write(),
            self.shift(1).first_day().before().write(),
        ]
    }
}

impl fmt::Display for Month {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "{:04}-{:02}", self.year, self.number)?;
        if self.start > 1 {
            write!(to, "~{:02}", self.start)?;
        }
        Ok(())
    }
}
