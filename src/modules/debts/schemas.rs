use utoipa::ToSchema;
use utoipa::openapi::Schema;

use super::domain::KINDS;
use crate::shared::types::schema::{New, Stored, one_of};

pub type NewDebt = New<DebtInput>;
pub type Debt = Stored<DebtInput, DebtMore>;
pub type NewPayment = New<PaymentInput>;
pub type Payment = Stored<PaymentInput>;

fn kind() -> Schema {
    one_of(&KINDS, "`owe`: debes. `lent`: te deben.")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct DebtInput {
    #[schema(schema_with = kind)]
    pub kind: String,
    /// Con quién
    #[schema(max_length = 40)]
    pub person: String,
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// Cuenta por la que pasó, si pasó por una
    #[schema(required)]
    pub account_id: Option<String>,
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
    /// Para cuándo
    #[schema(required, format = Date, examples("2026-01-31"))]
    pub due_date: Option<String>,
    /// Nota
    #[schema(nullable = false, max_length = 120)]
    pub note: Option<String>,
}

#[derive(ToSchema)]
pub struct DebtMore {
    /// Lo abonado
    pub paid: i64,
    pub payments: Vec<Payment>,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct PaymentInput {
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// Cuenta por la que pasó, si pasó por una
    #[schema(required)]
    pub account_id: Option<String>,
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
}
