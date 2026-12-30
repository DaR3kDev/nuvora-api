use serde::Serialize;
use thiserror::Error;

use crate::shared::types::money::format_money;

#[derive(Debug, Error, PartialEq)]
pub enum TransferError {
    #[error("Esa transferencia ya no existe.")]
    NotFound,
    #[error("Elige dos cuentas distintas.")]
    SameAccount,
    #[error("{name} solo tiene {} fuera de las cajitas.", format_money(*free))]
    HeldByPockets { name: String, free: i64 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub amount: i64,
    pub from_account_id: String,
    pub to_account_id: String,
    pub date: String,
    pub note: String,
}

impl Transfer {
    pub fn check(self) -> Result<Self, TransferError> {
        if self.from_account_id == self.to_account_id {
            return Err(TransferError::SameAccount);
        }
        Ok(self)
    }

    pub fn money(&self) -> Moved<'_> {
        Moved {
            amount: self.amount,
            from: &self.from_account_id,
            to: &self.to_account_id,
        }
    }
}

/// The part of a transfer that changes the balances.
#[derive(Clone, Copy)]
pub struct Moved<'a> {
    pub amount: i64,
    pub from: &'a str,
    pub to: &'a str,
}

impl Moved<'_> {
    /// How much an account changes with it.
    pub fn effect(self, account: &str) -> i64 {
        if account == self.to {
            self.amount
        } else if account == self.from {
            -self.amount
        } else {
            0
        }
    }
}

/// What an account has now.
pub struct Funds {
    pub id: String,
    pub name: String,
    pub balance: i64,
    /// What its pockets hold.
    pub reserved: i64,
}

/// Refuses to take money that a pocket of the accounts holds. An account without pockets can go
/// below zero, as with an expense: maybe an income is still to be recorded.
pub fn check_pockets(
    accounts: &[Funds],
    change_of: impl Fn(&str) -> i64,
) -> Result<(), TransferError> {
    for account in accounts {
        let had = account.balance - account.reserved;
        let has = had + change_of(&account.id);
        if has < 0 && has < had && account.reserved > 0 {
            return Err(TransferError::HeldByPockets {
                name: account.name.clone(),
                free: had.max(0),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_never_takes_the_money_of_a_pocket() {
        let moved = |amount| Moved {
            amount,
            from: "a",
            to: "b",
        };
        let check = |reserved, amount| {
            let account = Funds {
                id: "a".into(),
                name: "Banco".into(),
                balance: 100,
                reserved,
            };
            check_pockets(&[account], |id| moved(amount).effect(id))
        };
        assert_eq!(check(40, 60), Ok(()));
        let error = check(40, 61).unwrap_err().to_string();
        assert_eq!(error, "Banco solo tiene $\u{a0}60 fuera de las cajitas.");
        // Without pockets it can go below zero.
        assert_eq!(check(0, 500), Ok(()));
        assert_eq!(moved(5).effect("b"), 5);
        assert_eq!(moved(5).effect("c"), 0);
    }
}
