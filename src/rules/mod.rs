//! What does not depend on where it runs. The days, the months and the money are the same as in the
//! `rust/rules` of the app: `tests/rules.json` has the cases that both are checked with.

pub mod card;
mod day;
pub mod money;
pub mod month;
pub mod percent;
pub mod repeat;

pub fn is_day(text: &str) -> bool {
    day::Day::read(text).is_some()
}

/// Day in Colombia (UTC-5 all year), `offset` days from today, wherever the server runs.
pub fn bogota_day(now: i64, offset: i64) -> String {
    const HOUR: i64 = 60 * 60_000;
    crate::time::iso(now + (offset * 24 - 5) * HOUR)[..10].into()
}

/// `day` when it cannot be read.
pub fn days_before(day: &str, days: i64) -> String {
    day::Day::read(day).map_or_else(|| day.into(), |one| one.minus(days).write())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn answers_the_same_as_the_app() {
        let cases: Value = serde_json::from_str(include_str!("../../tests/rules.json")).unwrap();
        for (rule, cases) in cases.as_object().unwrap() {
            for case in cases.as_array().unwrap() {
                let (input, expected) = (&case[0], &case[1]);
                let number = |place: usize| input[place].as_i64().unwrap();
                let text = |place: usize| input[place].as_str().unwrap();
                let answer = match rule.as_str() {
                    "formatMoney" => json!(money::format_money(number(0))),
                    "shareOf" => json!(percent::share_of(number(0), input[1].as_f64().unwrap())),
                    "rangeOf" => json!(month::Month::read(text(0)).unwrap().range()),
                    "nextDay" => json!(card::next_day(number(0), text(1))),
                    "formatPercent" => json!(percent::format_percent(input[0].as_f64().unwrap())),
                    "nextDate" => json!(repeat::next_date(text(0), text(1), text(2))),
                    "shiftMonth" => {
                        let month = month::Month::read(text(0)).unwrap();
                        json!(month.shift(number(1)).to_string())
                    }
                    "splitSalary" => {
                        let percents: Vec<f64> = serde_json::from_value(input[1].clone()).unwrap();
                        json!(percent::split_salary(number(0), &percents))
                    }
                    "isDay" => json!(is_day(text(0))),
                    "isMonth" => json!(month::Month::read(text(0)).is_some()),
                    "cardStatus" => {
                        let card = &input[0];
                        let field = |name: &str| card[name].as_i64().unwrap();
                        let purchases = input[1]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|one| card::Purchase {
                                date: one["date"].as_str().unwrap().into(),
                                amount: one["amount"].as_i64().unwrap(),
                                installments: one["installments"].as_i64().unwrap(),
                            })
                            .collect::<Vec<_>>();
                        card::status(
                            field("cutoffDay"),
                            field("paymentDay"),
                            field("balance"),
                            &purchases,
                            text(2),
                        )
                        .unwrap()
                    }
                    other => panic!("{other}"),
                };
                assert_eq!(&answer, expected, "{rule} {input}");
            }
        }
    }

    #[test]
    fn the_day_ends_at_midnight_in_colombia() {
        // 2025-12-29T04:59:59.999Z
        assert_eq!(bogota_day(1_766_984_399_999, 0), "2025-12-28");
        assert_eq!(bogota_day(1_766_984_400_000, 0), "2025-12-29");
        assert_eq!(bogota_day(1_766_984_400_000, -62), "2025-10-28");
    }
}
