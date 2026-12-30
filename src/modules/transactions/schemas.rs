use utoipa::openapi::Schema;
use utoipa::{IntoParams, ToSchema};

use super::domain::TYPES;
use super::search::KINDS;
use crate::modules::transfers::schemas::Transfer;
use crate::shared::types::schema::{New, Stored, one_of};

pub type NewTransaction = New<TransactionInput>;
pub type Transaction = Stored<TransactionInput, Names>;

pub fn kind() -> Schema {
    one_of(&TYPES, "Ingreso o gasto")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct TransactionInput {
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
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
    /// Cuotas de una compra con tarjeta
    #[schema(nullable = false, minimum = 1, maximum = 48)]
    pub installments: Option<i64>,
}

/// The ones of its account and its category.
#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Names {
    pub account_name: String,
    pub category_name: String,
    pub category_icon: String,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct ImportRow {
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
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
    /// Distingue las filas idénticas de un mismo archivo
    #[schema(minimum = 0, maximum = 5000)]
    pub copy: i64,
}

#[derive(ToSchema)]
pub struct Import {
    #[schema(min_items = 1, max_items = 150)]
    pub rows: Vec<ImportRow>,
}

#[derive(ToSchema)]
pub struct Imported {
    /// Los que no estaban
    pub ids: Vec<String>,
}

#[derive(ToSchema)]
pub struct UndoneImport {
    #[schema(min_items = 1, max_items = 150)]
    pub ids: Vec<String>,
}

fn search_kind() -> Schema {
    one_of(&KINDS, "Gasto, ingreso o transferencia")
}

#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Filters {
    /// En la nota, la categoría y la cuenta, o el valor
    #[param(nullable = false, max_length = 60)]
    pub text: Option<String>,
    #[param(schema_with = search_kind, required = false)]
    pub kind: Option<String>,
    /// Desde
    #[param(nullable = false, format = Date, example = "2026-01-31")]
    pub from: Option<String>,
    /// Hasta
    #[param(nullable = false, format = Date, example = "2026-01-31")]
    pub to: Option<String>,
    /// Valor mínimo
    #[param(nullable = false, minimum = 0)]
    pub min: Option<i64>,
    /// Valor máximo
    #[param(nullable = false, minimum = 0)]
    pub max: Option<i64>,
}

#[derive(ToSchema)]
pub struct Found {
    /// Máximo 100
    pub transactions: Vec<Transaction>,
    /// Cuántos hay en total
    pub count: i64,
    pub income: i64,
    pub expense: i64,
    /// Máximo 100
    pub transfers: Vec<Transfer>,
}
