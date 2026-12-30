use serde_json::{Value as Json, json};

use super::domain::{History, months_up_to};
use super::export::{Cell, to_csv};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, Row, Value, transaction::Records};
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

/// What was encrypted goes in the note. The one of a debt says first with whom it is.
fn join_opened(row: &mut Row) {
    let opened = row.0.split_off(9);
    let texts = opened.into_iter().filter_map(|value| match value {
        Value::Text(text) if !text.is_empty() => Some(text),
        _ => None,
    });
    let texts: Vec<_> = texts.collect();
    if !texts.is_empty() {
        row.0[8] = Value::Text(texts.join(", "));
    }
}

/// Everything the user recorded, and how much it is.
pub async fn export<D: Database>(records: &Records<'_, D>) -> Done<(usize, String)> {
    let query = store::select_everything(&records.who);
    let mut answers = records.run(vec![query]).await?;
    records.cipher.open_rows(&mut answers[0], &store::SEALED)?;
    answers[0].iter_mut().for_each(join_opened);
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
