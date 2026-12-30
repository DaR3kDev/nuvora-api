use serde::Serialize;
use thiserror::Error;

use crate::shared::types::money::format_money;

pub const KINDS: [&str; 2] = ["owe", "lent"];

#[derive(Debug, Error, PartialEq)]
pub enum DebtError {
    #[error("Esa deuda ya no existe.")]
    NotFound,
    #[error("Ese abono ya no existe.")]
    PaymentNotFound,
    #[error("La fecha para pagar no puede ser antes de la deuda.")]
    DueBeforeDate,
    #[error("Los abonos sumarían {}, más que la deuda de {}.", format_money(*paid), format_money(*amount))]
    PaidTooMuch { amount: i64, paid: i64 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Debt {
    /// `owe` is money the user has to give back. `lent` is money they are owed.
    pub kind: &'static str,
    pub person: String,
    pub amount: i64,
    /// `None` when the money did not go through any account, or it was before using Nuvora.
    pub account_id: Option<String>,
    pub date: String,
    pub due_date: Option<String>,
    pub note: String,
}

impl Debt {
    pub fn check(self) -> Result<Self, DebtError> {
        if self.due_date.as_ref().is_some_and(|due| *due < self.date) {
            return Err(DebtError::DueBeforeDate);
        }
        Ok(self)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub amount: i64,
    pub account_id: Option<String>,
    pub date: String,
}

/// One that is saved.
pub struct Owed {
    pub amount: i64,
    pub account_id: Option<String>,
    /// With all its payments.
    pub paid: i64,
}

/// A debt cannot have more paid than what it was.
pub fn check_paid(amount: i64, paid: i64) -> Result<(), DebtError> {
    if paid > amount {
        return Err(DebtError::PaidTooMuch { amount, paid });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_pays_more_than_the_debt() {
        assert_eq!(check_paid(1000, 1000), Ok(()));
        let error = check_paid(1000, 1001).unwrap_err().to_string();
        let expected = "Los abonos sumarían $\u{a0}1.001, más que la deuda de $\u{a0}1.000.";
        assert_eq!(error, expected);
    }
}
