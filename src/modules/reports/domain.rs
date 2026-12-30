use serde::Serialize;

use crate::shared::types::month::Month;

/// Months shown side by side.
pub const MONTHS: usize = 6;

/// What went through a category in a month.
pub struct Total {
    /// Its place among the ones shown.
    pub month: usize,
    pub is_income: bool,
    pub amount: i64,
    pub category_id: String,
    pub category: String,
}

#[derive(Serialize)]
pub struct MonthTotal {
    month: String,
    income: i64,
    expense: i64,
}

#[derive(Serialize)]
pub struct Category {
    id: String,
    name: String,
    /// What was spent in each month.
    totals: [i64; MONTHS],
}

/// Totals of several months, to compare them.
#[derive(Serialize)]
pub struct History {
    months: [MonthTotal; MONTHS],
    categories: Vec<Category>,
}

/// The ones up to `last`, in order.
pub fn months_up_to(last: Month) -> [Month; MONTHS] {
    std::array::from_fn(|place| last.shift(place as i64 + 1 - MONTHS as i64))
}

impl History {
    pub fn new(months: [Month; MONTHS], totals: Vec<Total>) -> Self {
        let mut history = Self {
            months: months.map(|month| MonthTotal {
                month: month.to_string(),
                income: 0,
                expense: 0,
            }),
            categories: vec![],
        };
        for total in totals {
            let month = &mut history.months[total.month];
            if total.is_income {
                month.income += total.amount;
                continue;
            }
            month.expense += total.amount;
            let known = history
                .categories
                .iter()
                .position(|one| one.id == total.category_id);
            let place = known.unwrap_or_else(|| {
                history.categories.push(Category {
                    id: total.category_id,
                    name: total.category,
                    totals: [0; MONTHS],
                });
                history.categories.len() - 1
            });
            history.categories[place].totals[total.month] += total.amount;
        }
        history
    }
}
