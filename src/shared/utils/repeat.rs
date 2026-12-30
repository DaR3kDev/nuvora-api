//! When something happens again.

use crate::shared::types::day::Day;

pub const FREQUENCIES: [&str; 4] = ["weekly", "fortnight", "monthly", "yearly"];

/// The first date after `after` of something that started on `start`. Counting from the start keeps
/// a 31 as the end of every month, instead of moving to the 28 after February.
pub fn next_date(start: &str, frequency: &str, after: &str) -> Option<String> {
    let (first, last) = (Day::read(start)?, Day::read(after)?);
    if first > last {
        return Some(start.into());
    }
    let Day { year, month, .. } = last;
    let candidates = match frequency {
        "weekly" => vec![last.plus(7 - (last.number() - first.number()).rem_euclid(7))],
        // How salaries are paid in Colombia: the 15th and the last day.
        "fortnight" => vec![
            Day::in_month(year, month, 15),
            Day::in_month(year, month, 31),
            Day::in_month(year, month + 1, 15),
        ],
        "yearly" => vec![
            Day::in_month(year, first.month, first.day),
            Day::in_month(year + 1, first.month, first.day),
        ],
        _ => vec![
            Day::in_month(year, month, first.day),
            Day::in_month(year, month + 1, first.day),
        ],
    };
    let next = candidates.into_iter().find(|one| *one > last)?;
    Some(next.write())
}

/// The days of the month `day` from `since` to `today`, both included.
pub fn monthly_days(day: i64, since: &str, today: &str) -> Vec<String> {
    let (Some(since), Some(today)) = (Day::read(since), Day::read(today)) else {
        return vec![];
    };
    (0..)
        .map(|months| Day::in_month(since.year, since.month + months, day))
        .skip_while(|one| *one < since)
        .take_while(|one| *one <= today)
        .map(Day::write)
        .collect()
}
