use utoipa::ToSchema;

#[derive(ToSchema)]
pub struct Budget {
    /// El de la categoría
    pub id: String,
    pub name: String,
    /// Tope del mes
    #[schema(minimum = 1, examples(50000))]
    pub limit: i64,
    /// Lo gastado
    pub spent: i64,
}

#[derive(ToSchema)]
pub struct BudgetInput {
    /// Tope del mes
    #[schema(minimum = 1, examples(50000))]
    pub limit: i64,
}
