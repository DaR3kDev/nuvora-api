//! What each user records. The money is always in whole pesos.

pub mod accounts;
pub mod balances;
pub mod budgets;
pub mod categories;
mod contributions;
pub mod debts;
pub mod import;
mod income;
mod open_accounts;
pub mod pockets;
pub mod recurring;
pub mod salary_plan;
mod search;
pub mod streak;
pub mod transactions;
pub mod transfers;

use serde_json::{Value, json};

use crate::caller::Answer;
use crate::db::Row;

fn all(rows: &[Row], names: &[&str]) -> Value {
    rows.iter().map(|row| row.json(names)).collect()
}

fn saved(id: &str) -> Answer {
    Ok(json!({ "id": id }))
}

fn done() -> Answer {
    Ok(json!({ "ok": true }))
}
