use utoipa::ToSchema;
use utoipa::openapi::Schema;

use super::domain::{MOVEMENTS, STATUSES};
use crate::shared::types::schema::{New, Stored, one_of};

pub type NewPocket = New<PocketInput>;
pub type Pocket = Stored<PocketInput, PocketMore>;
pub type NewPocketMovement = New<PocketMovementInput>;

fn status() -> Schema {
    one_of(&STATUSES, "Estado")
}

fn movement() -> Schema {
    one_of(&MOVEMENTS, "Aportar, retirar o trasladar")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct PocketInput {
    /// Nombre
    #[schema(max_length = 40)]
    pub name: String,
    /// Descripción
    #[schema(nullable = false, max_length = 200)]
    pub description: Option<String>,
    /// Cuenta donde está su dinero. No cambia.
    pub account_id: String,
    /// Meta
    #[schema(required, minimum = 1, examples(50000))]
    pub goal_amount: Option<i64>,
    /// Fecha de la meta
    #[schema(required, format = Date, examples("2026-01-31"))]
    pub deadline: Option<String>,
    /// Aporte de cada mes
    #[schema(required, minimum = 1, examples(50000))]
    pub auto_amount: Option<i64>,
    /// Día del aporte
    #[schema(required, minimum = 1, maximum = 28)]
    pub auto_day: Option<i64>,
    /// Porcentaje, con máximo dos decimales
    #[schema(minimum = 0, maximum = 100)]
    pub income_percent: f64,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct PocketMore {
    pub account_name: String,
    #[schema(schema_with = status)]
    pub status: String,
    /// Lo que guarda
    pub balance: i64,
}

#[derive(ToSchema)]
pub struct PocketStatus {
    #[schema(schema_with = status)]
    pub status: String,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct PocketMovementInput {
    #[schema(schema_with = movement)]
    pub r#type: String,
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// Falta al aportar
    pub from_pocket_id: Option<String>,
    /// Falta al retirar
    pub to_pocket_id: Option<String>,
    /// Nota
    #[schema(nullable = false, max_length = 120)]
    pub note: Option<String>,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct PocketMovement {
    /// Identificador
    pub id: String,
    #[schema(schema_with = movement)]
    pub r#type: String,
    /// Quién lo hizo: la persona, un ingreso o el aporte del mes
    pub origin: String,
    /// Pesos enteros, mayor que cero
    #[schema(minimum = 1, examples(50000))]
    pub amount: i64,
    /// Identificador
    #[schema(required)]
    pub from_pocket_id: Option<String>,
    /// Identificador
    #[schema(required)]
    pub to_pocket_id: Option<String>,
    #[schema(required)]
    pub from_name: Option<String>,
    #[schema(required)]
    pub to_name: Option<String>,
    pub note: String,
    /// Fecha
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
}
