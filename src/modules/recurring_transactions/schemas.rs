use utoipa::ToSchema;
use utoipa::openapi::Schema;

use crate::modules::transactions::schemas::{Names, kind};
use crate::shared::types::schema::{New, Stored, one_of};
use crate::shared::utils::repeat::FREQUENCIES;

pub type NewRecurring = New<RecurringInput>;
pub type Recurring = Stored<RecurringInput, Stored<Start, Names>>;

fn frequency() -> Schema {
    one_of(&FREQUENCIES, "Cada cuánto")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct RecurringInput {
    #[schema(schema_with = kind)]
    pub r#type: String,
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// Categoría del mismo tipo
    pub category_id: String,
    /// Cuenta
    pub account_id: String,
    /// Nota
    #[schema(nullable = false, max_length = 120)]
    pub note: Option<String>,
    /// La próxima vez
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
    #[schema(schema_with = frequency)]
    pub frequency: String,
    /// En pausa no registra nada
    pub active: bool,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Start {
    /// Desde cuándo
    #[schema(format = Date, examples("2026-01-31"))]
    pub start_date: String,
}

#[derive(ToSchema)]
pub struct Made {
    /// Cuántos registró
    pub made: i64,
}
