//! Percentages have up to two decimals. Everything is done with whole hundredths of a percent, so
//! a decimal like 33.33 never leaves a rounding error in the pesos.

use serde::Serializer;

fn to_hundredths(percent: f64) -> i64 {
    (percent * 100.0).round() as i64
}

/// Whole pesos, rounded down.
pub fn share_of(amount: i64, percent: f64) -> i64 {
    amount * to_hundredths(percent) / 10_000
}

pub fn sum_percents(percents: impl IntoIterator<Item = f64>) -> f64 {
    percents.into_iter().map(to_hundredths).sum::<i64>() as f64 / 100.0
}

/// 12.5 → "12,5", the way decimals are written in Colombia.
pub fn format_percent(percent: f64) -> String {
    (to_hundredths(percent) as f64 / 100.0)
        .to_string()
        .replace('.', ",")
}

/// Whether it has two decimals at most.
pub fn is_exact(percent: f64) -> bool {
    (percent * 100.0 - to_hundredths(percent) as f64).abs() < 1e-6
}

/// For JSON, 50.0 is written 50, as the database keeps it.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub fn to_json<S: Serializer>(percent: &f64, to: S) -> Result<S::Ok, S::Error> {
    if percent.fract() == 0.0 {
        to.serialize_i64(*percent as i64)
    } else {
        to.serialize_f64(*percent)
    }
}

/// Whole pesos for each percentage, in order. When they add up to 100, the last one takes what
/// rounding leaves over, so the amounts add up to `total`.
pub fn split_salary(total: i64, percents: &[f64]) -> Vec<i64> {
    let mut amounts: Vec<i64> = percents.iter().map(|one| share_of(total, *one)).collect();
    let shared: i64 = amounts.iter().sum();
    if percents.iter().copied().map(to_hundredths).sum::<i64>() == 10_000
        && let Some(last) = amounts.last_mut()
    {
        *last += total - shared;
    }
    amounts
}
