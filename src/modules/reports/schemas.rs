use utoipa::ToSchema;

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Summary {
    /// Lo que hay en todas las cuentas
    pub balance: i64,
    /// De eso, lo que está en cajitas
    pub reserved: i64,
    pub account_count: i64,
    /// Del mes
    pub income: i64,
    /// Del mes
    pub expense: i64,
    pub expenses_by_category: Vec<CategoryTotal>,
}

#[derive(ToSchema)]
pub struct CategoryTotal {
    /// Identificador
    pub id: String,
    pub name: String,
    pub icon: String,
    pub total: i64,
}

#[derive(ToSchema)]
pub struct History {
    /// Seis meses
    pub months: Vec<MonthTotal>,
    pub categories: Vec<CategoryHistory>,
}

#[derive(ToSchema)]
pub struct MonthTotal {
    #[schema(examples("2026-01"))]
    pub month: String,
    pub income: i64,
    pub expense: i64,
}

#[derive(ToSchema)]
pub struct CategoryHistory {
    /// Identificador
    pub id: String,
    pub name: String,
    /// Uno por mes
    pub totals: Vec<i64>,
}

#[derive(ToSchema)]
pub struct Export {
    pub count: i64,
    /// Archivo que Excel abre en español
    pub csv: String,
}
