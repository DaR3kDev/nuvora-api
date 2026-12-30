//! One folder for each part of Nuvora, always with the same four files:
//!
//! - `domain`: what it is and its rules. Knows nothing of the web or the database.
//! - `application`: what a person can do with it.
//! - `infrastructure`: how it is kept in Turso.
//! - `presentation`: how it is asked and answered over HTTP.

pub mod accounts;
pub mod auth;
pub mod budgets;
pub mod categories;
pub mod debts;
pub mod pockets;
pub mod recurring_transactions;
pub mod reports;
pub mod salary_plan;
pub mod streak;
pub mod transactions;
pub mod transfers;
pub mod users;

use serde::Serialize;
use serde_json::{Value, json};

use crate::infrastructure::database::Row;
use crate::shared::Failure;
use crate::shared::types::caller::Answer;
use crate::shared::utils::check_same;

/// What a use case gives.
type Done<T> = Result<T, Failure>;

fn all(rows: &[Row], names: &[&str]) -> Value {
    rows.iter().map(|row| row.json(names)).collect()
}

/// Whether this same request already saved the record with that id. The column after the ones in
/// `names` tells if it is the user's: the id of somebody else's is as if it did not exist.
fn is_repeated(
    found: &[Row],
    names: &[&str],
    input: &impl Serialize,
    missing: impl Into<Failure>,
) -> Done<bool> {
    let Some(row) = found.first() else {
        return Ok(false);
    };
    if row.maybe_integer(names.len())? != Some(1) {
        return Err(missing.into());
    }
    check_same(&row.json(names), input)?;
    Ok(true)
}

fn saved(id: &str) -> Answer {
    Ok(json!({ "id": id }))
}

fn done() -> Answer {
    Ok(json!({ "ok": true }))
}

fn write(value: &impl Serialize) -> Answer {
    serde_json::to_value(value).map_err(|error| Failure::Broken(error.to_string()))
}
