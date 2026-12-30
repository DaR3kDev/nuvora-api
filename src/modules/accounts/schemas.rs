use utoipa::ToSchema;
use utoipa::openapi::Schema;

use super::domain::TYPES;
use crate::shared::types::schema::{New, Stored, one_of};

pub type NewAccount = New<AccountInput>;
pub type Account = Stored<AccountInput, AccountMore>;

fn kind() -> Schema {
    one_of(&TYPES, "Efectivo, banco, ahorros o tarjeta de crédito")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct AccountInput {
    /// Nombre
    #[schema(max_length = 40)]
    pub name: String,
    #[schema(schema_with = kind)]
    pub r#type: String,
    /// Saldo inicial. Negativo si empieza en deuda.
    pub initial_balance: i64,
    /// Cupo de la tarjeta
    #[schema(minimum = 1, examples(50000))]
    pub credit_limit: Option<i64>,
    /// Día de corte
    #[schema(minimum = 1, maximum = 31)]
    pub cutoff_day: Option<i64>,
    /// Día de pago
    #[schema(minimum = 1, maximum = 31)]
    pub payment_day: Option<i64>,
}

#[derive(ToSchema)]
pub struct AccountMore {
    pub archived: bool,
    /// Saldo de hoy
    pub balance: i64,
    /// Lo que guardan sus cajitas
    pub reserved: i64,
}

#[derive(ToSchema)]
pub struct Archived {
    pub archived: bool,
}

#[derive(ToSchema)]
pub struct CardStatus {
    #[schema(required)]
    pub status: Option<NextPayment>,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct NextPayment {
    /// Para no pagar intereses
    pub to_pay: i64,
    /// Hasta cuándo
    #[schema(format = Date, examples("2026-01-31"))]
    pub payment_date: String,
    /// Lo que va del próximo corte
    pub next: i64,
    /// Próximo corte
    #[schema(format = Date, examples("2026-01-31"))]
    pub next_cutoff: String,
}
