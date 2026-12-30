/// Largest amount a single field accepts, in whole pesos.
pub const MAX_AMOUNT: i64 = 999_999_999_999;

/// "1200000" → "1.200.000"
fn group_digits(digits: &str) -> String {
    let count = digits.chars().count();
    let mut grouped = String::with_capacity(count + count / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (count - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    grouped
}

/// 1200000 → "$ 1.200.000". The space does not break, so the sign never ends a line alone.
pub fn format_money(amount: i64) -> String {
    let sign = if amount < 0 { "-" } else { "" };
    format!(
        "{sign}$\u{a0}{}",
        group_digits(&amount.unsigned_abs().to_string())
    )
}
