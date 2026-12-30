//! Percentages have up to two decimals. Everything is done with whole hundredths of a percent, so
//! a decimal like 33.33 never leaves a rounding error in the pesos.

fn to_hundredths(percent: f64) -> i64 {
    (percent * 100.0).round() as i64
}

/// Whole pesos, rounded down.
pub fn share_of(amount: i64, percent: f64) -> i64 {
    amount * to_hundredths(percent) / 10_000
}
