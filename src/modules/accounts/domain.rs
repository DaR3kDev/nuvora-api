use serde::Serialize;
use thiserror::Error;

pub const TYPES: [&str; 4] = ["cash", "bank", "savings", CARD];
const CARD: &str = "card";

/// Why something cannot be done with an account, as the person reads it.
#[derive(Debug, Error, PartialEq)]
pub enum AccountError {
    #[error("Esa cuenta ya no existe.")]
    NotFound,
    #[error("Escribe los dos días, el de corte y el de pago, o ninguno.")]
    LoneDay,
    #[error("Una cuenta con cajitas no puede ser tarjeta de crédito.")]
    CardWithPockets,
    #[error("Para archivarla debe quedar en $\u{a0}0. Pasa el saldo a otra cuenta.")]
    HasMoney,
    #[error("Primero archiva o completa sus cajitas.")]
    HasOpenPockets,
    #[error("Primero pausa los movimientos que se repiten en ella.")]
    Repeats,
    #[error(
        "No se puede eliminar: la cuenta tiene movimientos, cajitas, deudas o movimientos que se repiten. Puedes archivarla."
    )]
    InUse,
    #[error("Elige una de tus cuentas.")]
    NotTheirs,
    #[error("«{0}» está archivada. Reactívala para usarla.")]
    Archived(String),
}

/// What a person writes of an account.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub name: String,
    pub r#type: &'static str,
    /// Negative when the account starts in debt.
    pub initial_balance: i64,
    // Only for credit cards. Without them, older versions of the app change nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit_limit: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutoff_day: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_day: Option<Option<i64>>,
}

impl Details {
    pub fn check(mut self) -> Result<Self, AccountError> {
        // One day without the other cannot tell what to pay.
        if self.cutoff_day.flatten().is_some() != self.payment_day.flatten().is_some() {
            return Err(AccountError::LoneDay);
        }
        if self.r#type != CARD {
            (self.credit_limit, self.cutoff_day, self.payment_day) =
                (Some(None), Some(None), Some(None));
        }
        Ok(self)
    }
}

/// One that is saved, with the money it has.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub initial_balance: i64,
    pub archived: bool,
    pub credit_limit: Option<i64>,
    pub cutoff_day: Option<i64>,
    pub payment_day: Option<i64>,
    pub balance: i64,
    /// What its pockets hold.
    pub reserved: i64,
}

impl Account {
    /// The days of cutoff and payment, when it is a card that has them.
    pub fn billing_days(&self) -> Option<(i64, i64)> {
        (self.r#type == CARD)
            .then_some(self.cutoff_day.zip(self.payment_day))
            .flatten()
    }
}

/// What an account still has pending.
#[derive(Default)]
pub struct Pending {
    pub balance: i64,
    pub has_open_pockets: bool,
    pub repeats: bool,
}

impl Pending {
    /// An archived account must have nothing pending: nobody would see it.
    pub fn check_archive(&self) -> Result<(), AccountError> {
        if self.balance != 0 {
            Err(AccountError::HasMoney)
        } else if self.has_open_pockets {
            Err(AccountError::HasOpenPockets)
        } else if self.repeats {
            Err(AccountError::Repeats)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(r#type: &'static str, cutoff: Option<i64>, payment: Option<i64>) -> Details {
        Details {
            name: "Una".into(),
            r#type,
            initial_balance: 0,
            credit_limit: Some(Some(100)),
            cutoff_day: Some(cutoff),
            payment_day: Some(payment),
        }
    }

    #[test]
    fn only_a_card_has_billing_days_and_needs_both() {
        let card = details("card", Some(15), Some(28)).check().unwrap();
        assert_eq!(card.cutoff_day, Some(Some(15)));
        let bank = details("bank", Some(15), Some(28)).check().unwrap();
        assert_eq!(
            (bank.credit_limit, bank.cutoff_day),
            (Some(None), Some(None))
        );
        for (cutoff, payment) in [(Some(15), None), (None, Some(28))] {
            let error = details("card", cutoff, payment).check().unwrap_err();
            assert_eq!(error, AccountError::LoneDay);
        }
    }

    #[test]
    fn only_an_empty_account_is_archived() {
        let pending = |balance, has_open_pockets, repeats| Pending {
            balance,
            has_open_pockets,
            repeats,
        };
        assert!(pending(0, false, false).check_archive().is_ok());
        for (pending, error) in [
            (pending(-1, true, true), AccountError::HasMoney),
            (pending(0, true, true), AccountError::HasOpenPockets),
            (pending(0, false, true), AccountError::Repeats),
        ] {
            assert_eq!(pending.check_archive(), Err(error));
        }
    }
}
