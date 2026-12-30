use serde::Serialize;
use thiserror::Error;

use crate::shared::types::money::format_money;
use crate::shared::types::percent::{format_percent, sum_percents, to_json};

pub const STATUSES: [&str; 4] = ["active", "paused", "completed", "archived"];
pub const MOVEMENTS: [&str; 3] = ["deposit", "withdrawal", "transfer"];

#[derive(Debug, Error, PartialEq)]
pub enum PocketError {
    #[error("Esa cajita ya no existe.")]
    NotFound,
    #[error("Elige qué día del mes se hace el aporte.")]
    MissingAutoDay,
    #[error("Escribe cuánto se aporta cada mes.")]
    MissingAutoAmount,
    #[error("Una tarjeta de crédito no puede tener cajitas.")]
    OnCard,
    #[error(
        "Las otras cajitas de esta cuenta ya reparten el {} % de los ingresos. Queda {} %.",
        format_percent(*taken), format_percent(*free)
    )]
    TooMuchIncome { taken: f64, free: f64 },
    #[error("No se puede cambiar la cuenta de una cajita.")]
    AnotherAccount,
    #[error("Retira o traslada el dinero antes de archivar la cajita.")]
    HasMoney,
    #[error("No se puede eliminar: la cajita tiene historial. Archívala.")]
    HasHistory,
    #[error("Reactiva «{0}» para agregarle dinero.")]
    Closed(String),
    #[error("«{name}» solo tiene {}.", format_money(*balance))]
    NotEnough { name: String, balance: i64 },
    #[error("La cuenta solo tiene {} disponibles.", format_money(*.0))]
    NotAvailable(i64),
    #[error("Elige dos cajitas distintas.")]
    SamePocket,
    #[error("Solo puedes trasladar entre cajitas de la misma cuenta.")]
    DifferentAccounts,
}

/// The ones that receive money.
pub fn is_open(status: &str) -> bool {
    matches!(status, "active" | "paused")
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pocket {
    pub name: String,
    pub description: String,
    /// Fixed once the pocket exists: its money lives in this account.
    pub account_id: String,
    pub goal_amount: Option<i64>,
    pub deadline: Option<String>,
    /// Monthly contribution.
    pub auto_amount: Option<i64>,
    pub auto_day: Option<i64>,
    #[serde(serialize_with = "to_json")]
    pub income_percent: f64,
}

impl Pocket {
    pub fn check(self) -> Result<Self, PocketError> {
        match (self.auto_amount, self.auto_day) {
            (Some(_), None) => Err(PocketError::MissingAutoDay),
            (None, Some(_)) => Err(PocketError::MissingAutoAmount),
            _ => Ok(self),
        }
    }
}

/// One that is saved.
pub struct Current {
    pub account_id: String,
    pub status: String,
    pub income_percent: f64,
    pub balance: i64,
}

impl Current {
    pub fn check_status(&self, status: &str) -> Result<(), PocketError> {
        if status == "archived" && self.balance != 0 {
            return Err(PocketError::HasMoney);
        }
        Ok(())
    }
}

/// The pockets of an account that receive money cannot ask for more than the whole income.
/// `others` is what the rest of them ask for.
pub fn check_percent(others: &[f64], percent: f64) -> Result<(), PocketError> {
    let taken = sum_percents(others.iter().copied());
    let free = sum_percents([100.0, -taken]);
    if percent > free {
        return Err(PocketError::TooMuchIncome { taken, free });
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Movement {
    pub r#type: &'static str,
    pub from_pocket_id: Option<String>,
    pub to_pocket_id: Option<String>,
    pub amount: i64,
    pub note: String,
}

/// A pocket that gives or receives money.
pub struct Funds {
    pub name: String,
    pub status: String,
    pub account_id: String,
    pub balance: i64,
    /// What its account has outside of the pockets.
    pub available: i64,
}

impl Movement {
    pub fn check(&self, from: Option<&Funds>, to: Option<&Funds>) -> Result<(), PocketError> {
        // One that was chosen and is not there.
        if self.from_pocket_id.is_some() != from.is_some()
            || self.to_pocket_id.is_some() != to.is_some()
        {
            return Err(PocketError::NotFound);
        }
        if let Some(to) = to
            && !is_open(&to.status)
        {
            return Err(PocketError::Closed(to.name.clone()));
        }
        if let Some(from) = from
            && self.amount > from.balance
        {
            return Err(PocketError::NotEnough {
                name: from.name.clone(),
                balance: from.balance,
            });
        }
        match (from, to) {
            (Some(_), Some(_)) if self.from_pocket_id == self.to_pocket_id => {
                Err(PocketError::SamePocket)
            }
            (Some(from), Some(to)) if from.account_id != to.account_id => {
                Err(PocketError::DifferentAccounts)
            }
            (None, Some(to)) if self.amount > to.available => {
                Err(PocketError::NotAvailable(to.available.max(0)))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pockets_of_an_account_share_one_income() {
        assert_eq!(check_percent(&[33.33, 33.33], 33.34), Ok(()));
        let error = check_percent(&[33.33, 33.33], 33.35).unwrap_err();
        let expected = "Las otras cajitas de esta cuenta ya reparten el 66,66 % de los ingresos. Queda 33,34 %.";
        assert_eq!(error.to_string(), expected);
    }

    #[test]
    fn a_movement_never_uses_money_that_is_not_there() {
        let funds = |account: &str, status: &str| Funds {
            name: "Viaje".into(),
            status: status.into(),
            account_id: account.into(),
            balance: 100,
            available: 50,
        };
        let check = |from: Option<Funds>, to: Option<Funds>, amount| {
            let movement = Movement {
                r#type: "transfer",
                from_pocket_id: from.as_ref().map(|_| "x".into()),
                to_pocket_id: to.as_ref().map(|_| "y".into()),
                amount,
                note: String::new(),
            };
            movement.check(from.as_ref(), to.as_ref())
        };
        let open = || Some(funds("a", "active"));
        assert_eq!(check(None, open(), 50), Ok(()));
        assert_eq!(check(None, open(), 51), Err(PocketError::NotAvailable(50)));
        assert_eq!(check(open(), None, 100), Ok(()));
        assert!(matches!(
            check(open(), None, 101),
            Err(PocketError::NotEnough { .. })
        ));
        assert_eq!(check(open(), open(), 100), Ok(()));
        let other = Some(funds("b", "active"));
        assert_eq!(check(open(), other, 1), Err(PocketError::DifferentAccounts));
        let closed = Some(funds("a", "completed"));
        assert!(matches!(
            check(None, closed, 1),
            Err(PocketError::Closed(_))
        ));
    }
}
