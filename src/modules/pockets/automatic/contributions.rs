//! The monthly contributions.

use super::domain::Due;
pub use super::infrastructure::select_scheduled as select;
use super::infrastructure::{self as store, read_ids, read_numbers, read_scheduled};
use crate::infrastructure::database::{Database, Row, transaction::Records};
use crate::modules::Done;
use crate::shared::utils::bogota_day;

/// With the answers to `select`.
fn due(answers: &[Vec<Row>], now: i64) -> Done<Due> {
    Ok(Due::new(
        read_scheduled(&answers[0])?,
        &read_ids(&answers[1])?,
        read_numbers(&answers[2])?,
        &bogota_day(now, 0),
    ))
}

/// Whether there is something to write.
pub fn are_due(answers: &[Vec<Row>], now: i64) -> Done<bool> {
    Ok(!due(answers, now)?.is_empty())
}

/// Safe to call at any time: the id of each one comes from its pocket and month. Returns how many
/// it made.
pub async fn make<D: Database>(records: &Records<'_, D>) -> Done<usize> {
    records
        .change(async |change| {
            let who = change.who;
            // Read again: another phone could have made them in between.
            let answers = change.read(select(who).into()).await?;
            let Due { deposits, complete } = due(&answers, who.now)?;
            if !complete.is_empty() {
                change.write(store::start_tomorrow(who, &complete));
            }
            if !deposits.is_empty() {
                change.write(store::insert_deposits(who, &deposits));
            }
            Ok(deposits.len())
        })
        .await
}
