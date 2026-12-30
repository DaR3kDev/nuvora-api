use serde_json::{Value as Json, json};

use super::domain::{History, months_up_to};
use super::export::{Cell, to_csv};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, Value, transaction::Records};
use crate::modules::{Done, all};
use crate::shared::types::month::Month;

/// What there is now, and what came in and went out in a month.
pub async fn summary<D: Database>(records: &Records<'_, D>, month: Month) -> Done<Json> {
    let answers = records
        .run(store::select_summary(&records.who, &month.range()))
        .await?;
    let (money, month) = (&answers[0][0], &answers[1][0]);
    Ok(json!({
        "balance": money.integer(0)?, "reserved": money.integer(1)?, "accountCount": money.integer(2)?,
        "income": month.integer(0)?, "expense": month.integer(1)?,
        "expensesByCategory": all(&answers[2], &["id", "name", "icon", "total"]),
    }))
}

/// The months up to the one asked for.
pub async fn history<D: Database>(records: &Records<'_, D>, last: Month) -> Done<History> {
    let months = months_up_to(last);
    let [first, _] = months[0].range();
    let ends = months.map(|month| {
        let [_, end] = month.range();
        end
    });
    let query = store::select_history(&records.who, &first, &ends);
    let answers = records.run(vec![query]).await?;
    let totals = answers[0]
        .iter()
        .map(store::read_total)
        .collect::<Result<_, _>>()?;
    Ok(History::new(months, totals))
}

/// Everything the user recorded, and how much it is.
pub async fn export<D: Database>(records: &Records<'_, D>) -> Done<(usize, String)> {
    let query = store::select_everything(&records.who);
    let answers = records.run(vec![query]).await?;
    let rows = answers[0].iter().map(|row| {
        let cells = row.0.iter().map(|value| match value {
            Value::Integer(number) => Cell::Number(*number),
            Value::Text(text) => Cell::Text(text),
            Value::Null | Value::Real(_) => Cell::Empty,
        });
        cells.collect()
    });
    Ok((answers[0].len(), to_csv(rows)))
}
