use utoipa::{IntoParams, ToSchema};

#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OnDay {
    /// El día de hoy en el teléfono
    #[param(format = Date, example = "2026-01-31")]
    pub day: String,
}

#[derive(ToSchema)]
pub struct QuietDay {
    /// Hoy
    #[schema(format = Date, examples("2026-01-31"))]
    pub date: String,
}

#[derive(ToSchema)]
pub struct Streak {
    /// Días seguidos con algo anotado
    pub days: i64,
    /// Si hoy ya cuenta
    pub today: bool,
}
