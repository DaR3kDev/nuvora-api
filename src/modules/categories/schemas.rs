use utoipa::ToSchema;
use utoipa::openapi::Schema;

use super::domain::TYPES;
use crate::shared::types::schema::{New, Stored, one_of};

pub type NewCategory = New<CategoryInput>;
pub type Category = Stored<CategoryInput>;

fn kind() -> Schema {
    one_of(&TYPES, "Ingreso o gasto")
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct CategoryInput {
    /// Nombre
    #[schema(max_length = 40)]
    pub name: String,
    #[schema(schema_with = kind)]
    pub r#type: String,
    /// Icono
    #[schema(examples("cart"))]
    pub icon: String,
    /// Parte del plan de salario donde cuenta
    pub salary_part_id: Option<String>,
}
