use super::application;
use super::domain::StreakError;
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::write;
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::{Fields, NOT_A_DAY};
use crate::shared::types::schema::Wrong;
use crate::shared::utils::is_day;

impl From<StreakError> for Failure {
    fn from(error: StreakError) -> Self {
        Self::told(400, error.to_string())
    }
}

/// The one that is alive on a day, which the phone says: it knows where it is.
#[utoipa::path(
    get,
    path = "/api/streak",
    tag = "Reportes",
    summary = "Racha de días",
    params(schemas::OnDay),
    responses((status = 200, body = schemas::Streak), Wrong)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let day = caller.request.asked("day").filter(|day| is_day(day));
    let day = day.ok_or(Failure::said(400, NOT_A_DAY))?;
    write(&application::get(caller, &day).await?)
}

#[utoipa::path(
    post,
    path = "/api/streak",
    tag = "Reportes",
    summary = "Marcar un día sin gastos",
    request_body = schemas::QuietDay,
    responses((status = 200, body = schemas::Streak), Wrong)
)]
pub async fn mark_quiet<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let date = Fields::read(caller.request)?.date()?;
    write(&application::mark_quiet(caller, &date).await?)
}
