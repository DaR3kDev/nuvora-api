use serde::Serialize;
use serde_json::json;
use thiserror::Error;
use validator::ValidateLength;

use crate::shared::utils::digest;

pub const TYPES: [&str; 2] = ["income", "expense"];
/// Movements that an import brings at once.
pub const MAX_ROWS: u64 = 150;
const IMPORTED: &str = "import_";

#[derive(Debug, Error, PartialEq)]
pub enum TransactionError {
    #[error("Ese movimiento ya no existe.")]
    NotFound,
    #[error("Elige una categoría del mismo tipo que el movimiento.")]
    WrongCategory,
    #[error("Se importan máximo {MAX_ROWS} movimientos a la vez.")]
    TooManyRows,
    #[error("Una cuenta o categoría ya no está disponible. Vuelve a elegirlas.")]
    NotAvailable,
    #[error("No hay nada para deshacer.")]
    NothingToUndo,
}

/// What a movement and one that repeats have in common.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct What {
    /// The sign of the amount comes from it.
    pub r#type: &'static str,
    pub amount: i64,
    pub category_id: String,
    pub account_id: String,
    pub note: String,
}

impl What {
    pub fn is_income(&self) -> bool {
        self.r#type == "income"
    }
}

#[derive(Debug, Serialize)]
pub struct Transaction {
    #[serde(flatten)]
    pub what: What,
    pub date: String,
    /// Of a purchase with a credit card. Missing in what older versions of the app send.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installments: Option<i64>,
}

/// What a saved one does to the money.
pub struct Effect {
    pub r#type: String,
    pub amount: i64,
    pub account_id: String,
}

impl Effect {
    pub fn is_the_same(&self, what: &What) -> bool {
        self.r#type == what.r#type
            && self.amount == what.amount
            && self.account_id == what.account_id
    }

    pub fn is_expense(&self) -> bool {
        self.r#type == "expense"
    }
}

/// A row of a file.
pub struct ImportRow {
    pub what: What,
    pub date: String,
    /// Tells apart the ones of the same file that are identical.
    pub copy: i64,
}

#[derive(Serialize)]
pub struct Imported {
    id: String,
    #[serde(flatten)]
    what: What,
    date: String,
}

impl Imported {
    /// The same row always gets the same id: importing a file again does not repeat its movements.
    pub fn new(user: &str, ImportRow { what, date, copy }: ImportRow) -> Self {
        let What {
            account_id,
            r#type,
            amount,
            note,
            ..
        } = &what;
        let text = json!([user, account_id, r#type, amount, date, note, copy]).to_string();
        let id = format!("{IMPORTED}{}", digest(text));
        Self { id, what, date }
    }
}

/// Only what an import brought can be taken back at once.
pub fn check_undo(ids: &[String]) -> Result<(), TransactionError> {
    let are_imported = ids.iter().all(|id| id.starts_with(IMPORTED));
    if !ids.validate_length(Some(1), Some(MAX_ROWS), None) || !are_imported {
        return Err(TransactionError::NothingToUndo);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_has_the_same_id_as_in_version_2() {
        let what = What {
            r#type: "expense",
            amount: 5000,
            category_id: "c".into(),
            account_id: "a".into(),
            note: "Pan \"de\" ñame\t☕\u{1}/".into(),
        };
        let row = ImportRow {
            what,
            date: "2026-01-02".into(),
            copy: 1,
        };
        assert_eq!(
            Imported::new("u", row).id,
            "import_eccf42696119012265e8a926b2d4211bd2bf4705071ddc9d86a98e0762c88035"
        );
    }

    #[test]
    fn only_what_was_imported_is_undone() {
        assert!(check_undo(&["import_1".into()]).is_ok());
        assert!(check_undo(&[]).is_err());
        assert!(check_undo(&["import_1".into(), "otro".into()]).is_err());
    }
}
