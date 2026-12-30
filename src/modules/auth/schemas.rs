use utoipa::ToSchema;

use crate::modules::users::schemas::User;

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Session {
    /// Identificador
    pub id: String,
    /// Clave de la sesión
    pub token: String,
    /// Identificador
    pub user_id: String,
    #[schema(format = DateTime)]
    pub expires_at: String,
    pub ip_address: String,
    pub user_agent: String,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
}

#[derive(ToSchema)]
pub struct Inside {
    pub session: Session,
    pub user: User,
}

#[derive(ToSchema)]
pub struct SignedUp {
    pub token: String,
    pub user: User,
}

#[derive(ToSchema)]
pub struct SignedIn {
    pub redirect: bool,
    pub token: String,
    pub user: User,
}

#[derive(ToSchema)]
pub struct SignedOut {
    pub success: bool,
}

#[derive(ToSchema)]
pub struct NewCode {
    /// Solo se muestra esta vez
    pub code: String,
}

#[derive(ToSchema)]
pub struct NextCode {
    /// El próximo código
    pub code: String,
}

#[derive(ToSchema)]
#[schema(rename_all = "camelCase")]
pub struct Device {
    /// Identificador
    pub id: String,
    /// Navegador y sistema
    pub name: String,
    pub is_app: bool,
    /// Si es desde donde se pregunta
    pub current: bool,
    /// Milisegundos desde 1970
    pub since: i64,
    /// Milisegundos desde 1970
    pub last_used: i64,
}
