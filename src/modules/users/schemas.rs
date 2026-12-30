use utoipa::ToSchema;

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct User {
    /// Identificador
    pub id: String,
    /// Nombre
    pub name: String,
    /// Usuario
    #[schema(required)]
    pub username: Option<String>,
    /// Dibujo del perfil
    #[schema(required, examples("symbol:fox"))]
    pub image: Option<String>,
    /// Día en que empieza su mes
    #[schema(minimum = 1, maximum = 31)]
    pub month_start: i64,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
}

#[derive(ToSchema)]
pub struct Updated {
    pub status: bool,
}

#[derive(ToSchema)]
pub struct PasswordChanged {
    /// La nueva clave, si se cerraron las demás sesiones
    #[schema(required)]
    pub token: Option<String>,
    pub user: User,
}

#[derive(ToSchema)]
pub struct Deleted {
    pub success: bool,
    pub message: String,
}
