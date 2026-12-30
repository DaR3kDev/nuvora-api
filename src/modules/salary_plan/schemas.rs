use utoipa::ToSchema;
use utoipa::openapi::Schema;

use super::domain::KINDS;
use crate::shared::types::schema::{Stored, one_of};

pub type SalaryPart = Stored<SalaryPartInput>;

fn kind() -> Schema {
    one_of(&KINDS, "`spend`: tope para gastar. `save`: meta de ahorro.")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct SalaryPartInput {
    /// Identificador de la parte
    #[schema(format = "uuid")]
    pub id: String,
    /// Nombre
    #[schema(max_length = 30)]
    pub name: String,
    /// Porcentaje, con máximo dos decimales
    #[schema(minimum = 1, maximum = 100)]
    pub percent: f64,
    #[schema(schema_with = kind)]
    pub kind: String,
    /// Categorías de gasto que cuentan en ella
    pub category_ids: Vec<String>,
    /// Cajita que cuenta en una parte de ahorro
    pub pocket_id: Option<String>,
}

#[derive(ToSchema)]
pub struct SalaryPlanInput {
    /// Sueldo fijo, o vacío para repartir los ingresos del mes
    #[schema(required, minimum = 1, examples(50000))]
    pub salary: Option<i64>,
    /// Suman máximo 100 %
    #[schema(min_items = 1, max_items = 10)]
    pub parts: Vec<SalaryPartInput>,
}

#[derive(ToSchema)]
pub struct SalaryPlan {
    #[schema(required)]
    pub salary: Option<i64>,
    pub parts: Vec<SalaryPart>,
}

#[derive(ToSchema)]
pub struct SalaryMonth {
    #[schema(required)]
    pub plan: Option<SalaryPlan>,
    /// Lo que se reparte
    pub total: i64,
    pub parts: Vec<SalaryPartMonth>,
    pub unassigned: Unassigned,
}

#[derive(ToSchema)]
pub struct SalaryPartMonth {
    /// Identificador
    pub id: String,
    pub name: String,
    #[schema(schema_with = kind)]
    pub kind: String,
    /// Lo que le toca
    pub assigned: i64,
    /// Lo usado
    pub used: i64,
    /// Lo guardado en cajitas
    pub pocketed: i64,
    pub categories: Vec<CategorySpent>,
}

#[derive(ToSchema)]
pub struct Unassigned {
    /// Lo usado
    pub used: i64,
    /// Lo guardado en cajitas
    pub pocketed: i64,
    pub categories: Vec<CategorySpent>,
}

#[derive(ToSchema)]
pub struct CategorySpent {
    /// Identificador
    pub id: String,
    pub name: String,
    pub total: i64,
}
