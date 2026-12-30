use utoipa::ToSchema;

use crate::shared::types::schema::{New, Stored};

pub type NewTransfer = New<TransferInput>;
pub type Transfer = Stored<TransferInput, Names>;

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct TransferInput {
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// De dónde sale
    pub from_account_id: String,
    /// A dónde llega
    pub to_account_id: String,
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
    /// Nota
    #[schema(nullable = false, max_length = 120)]
    pub note: Option<String>,
}

/// The ones of its accounts.
#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Names {
    pub from_name: String,
    pub to_name: String,
}
