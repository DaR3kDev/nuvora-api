use serde_json::json;

use crate::caller::{Answer, Caller};
use crate::db::Database;
use crate::http::Failure;
use crate::{mine, owner};

/// Months shown side by side.
const MONTHS: usize = 6;

struct Category {
    id: String,
    name: String,
    totals: [i64; MONTHS],
}

/// Totals of the months up to the one asked for, to compare them.
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let last = caller.month()?;
    let months: [_; MONTHS] =
        std::array::from_fn(|place| last.shift(place as i64 + 1 - MONTHS as i64));
    let [first, _] = months[0].range();
    let ends = months.map(|month| month.range()[1].clone());
    let query = mine!(
        caller.who,
        [
            "SELECT CASE WHEN t.date <= ?4 THEN 0 WHEN t.date <= ?5 THEN 1 WHEN t.date <= ?6 THEN 2
               WHEN t.date <= ?7 THEN 3 WHEN t.date <= ?8 THEN 4 ELSE 5 END AS month,
               t.type, SUM(t.amount), c.id, c.name
             FROM transactions t JOIN categories c ON c.id = t.category_id
             WHERE t.date BETWEEN ?3 AND ?9 AND t.user_id = ",
            owner!(),
            " GROUP BY month, t.type, c.id"
        ],
        &first,
        &ends[0],
        &ends[1],
        &ends[2],
        &ends[3],
        &ends[4],
        &ends[5]
    );
    let rows = caller.run(vec![query]).await?.remove(0);
    let (mut income, mut expense) = ([0; MONTHS], [0; MONTHS]);
    let mut categories: Vec<Category> = vec![];
    for row in &rows {
        let (place, total) = (row.integer(0)? as usize, row.integer(2)?);
        if row.text(1)? == "income" {
            income[place] += total;
            continue;
        }
        expense[place] += total;
        let id = row.text(3)?;
        if let Some(category) = categories.iter_mut().find(|one| one.id == id) {
            category.totals[place] += total;
        } else {
            let mut totals = [0; MONTHS];
            totals[place] = total;
            categories.push(Category {
                id: id.into(),
                name: row.text(4)?.into(),
                totals,
            });
        }
    }
    let months = months.iter().enumerate().map(|(place, month)| {
        json!({ "month": month.to_string(), "income": income[place], "expense": expense[place] })
    });
    let categories = categories
        .iter()
        .map(|one| json!({ "id": one.id, "name": one.name, "totals": one.totals }));
    Ok::<_, Failure>(json!({
        "months": months.collect::<Vec<_>>(), "categories": categories.collect::<Vec<_>>()
    }))
}
