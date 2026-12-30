use serde_json::json;

use super::application;
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::write;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::schema::{OfMonth, Wrong};

#[utoipa::path(
    get,
    path = "/api/summary",
    tag = "Reportes",
    summary = "Resumen de un mes",
    params(OfMonth),
    responses((status = 200, body = schemas::Summary), Wrong)
)]
pub async fn summary<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::summary(caller, caller.month()?).await
}

#[utoipa::path(
    get,
    path = "/api/history",
    tag = "Reportes",
    summary = "Comparar seis meses",
    params(OfMonth),
    responses((status = 200, body = schemas::History), Wrong)
)]
pub async fn history<D: Database>(caller: &Caller<'_, D>) -> Answer {
    write(&application::history(caller, caller.month()?).await?)
}

#[utoipa::path(
    get,
    path = "/api/export",
    tag = "Reportes",
    summary = "Exportar todo",
    responses((status = 200, body = schemas::Export))
)]
pub async fn export<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let (count, csv) = application::export(caller).await?;
    Ok(json!({ "count": count, "csv": csv }))
}
