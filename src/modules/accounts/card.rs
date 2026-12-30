//! What to pay of a credit card and when, without interest.

use serde_json::{Value, json};

use crate::shared::types::day::Day;

/// The first `day` of a month that comes after `date`.
fn next(day: i64, date: Day) -> Day {
    let in_month = Day::in_month(date.year, date.month, day);
    if in_month > date {
        in_month
    } else {
        Day::in_month(date.year, date.month + 1, day)
    }
}

#[cfg(test)]
pub fn next_day(day: i64, date: &str) -> String {
    Day::read(date).map_or_else(String::new, |date| next(day, date).write())
}

/// The last cutoff that already ended. What is bought on the day itself still counts in it.
fn last_cutoff(cutoff_day: i64, today: Day) -> Day {
    let in_month = Day::in_month(today.year, today.month, cutoff_day);
    if in_month < today {
        in_month
    } else {
        Day::in_month(today.year, today.month - 1, cutoff_day)
    }
}

pub struct Purchase {
    pub date: String,
    pub amount: i64,
    pub installments: i64,
}

impl Purchase {
    /// The part that the statements up to a cutoff have asked for.
    fn billed_up_to(&self, cutoff_day: i64, cutoff: Day) -> i64 {
        let Some(date) = Day::read(&self.date) else {
            return self.amount;
        };
        // The first statement is the one that ends on the day of the purchase or after it.
        let is_late = date > Day::in_month(date.year, date.month, cutoff_day);
        let month_of = |day: Day| day.year * 12 + day.month;
        let statements = month_of(cutoff) - (month_of(date) + i64::from(is_late)) + 1;
        let count = statements.clamp(0, self.installments);
        // The last one takes what rounding leaves over.
        if count == self.installments {
            self.amount
        } else {
            self.amount / self.installments * count
        }
    }
}

/// The debt that no statement has asked for yet can wait; the rest is due, so what was paid is
/// already discounted from it. `balance` is negative when it is owed.
pub fn status(
    cutoff_day: i64,
    payment_day: i64,
    balance: i64,
    purchases: &[Purchase],
    today: &str,
) -> Option<Value> {
    let cutoff = last_cutoff(cutoff_day, Day::read(today)?);
    let next_cutoff = next(cutoff_day, cutoff);
    let due_by = |day: Day| {
        let waiting: i64 = purchases
            .iter()
            .map(|purchase| purchase.amount - purchase.billed_up_to(cutoff_day, day))
            .sum();
        ((-balance).max(0) - waiting).max(0)
    };
    let to_pay = due_by(cutoff);
    Some(json!({
        "toPay": to_pay,
        "paymentDate": next(payment_day, cutoff).write(),
        "next": due_by(next_cutoff) - to_pay,
        "nextCutoff": next_cutoff.write(),
    }))
}
