//! What each user records. The money is always in whole pesos.

pub mod accounts;
mod balances;
pub mod categories;
mod contributions;
pub mod debts;
mod income;
mod open_accounts;
pub mod pockets;
pub mod recurring;
mod search;
pub mod transactions;
pub mod transfers;

use serde_json::{Value, json};

use crate::caller::{Answer, Caller};
use crate::db::{Database, Row};
use crate::http::Failure;
use crate::rules::month::Month;

fn all(rows: &[Row], names: &[&str]) -> Value {
    rows.iter().map(|row| row.json(names)).collect()
}

fn saved(id: &str) -> Answer {
    Ok(json!({ "id": id }))
}

fn done() -> Answer {
    Ok(json!({ "ok": true }))
}

/// First and last day of the month in the address.
fn asked_month<D: Database>(caller: &Caller<'_, D>) -> Result<[String; 2], Failure> {
    caller
        .request
        .asked("month")
        .and_then(|month| Month::read(&month))
        .map(Month::range)
        .ok_or(Failure::said(400, "Usa el formato AAAA-MM para el mes."))
}
