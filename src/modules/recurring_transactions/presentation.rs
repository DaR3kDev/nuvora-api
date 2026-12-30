use serde_json::json;

use super::application;
use super::domain::{Recurring, RecurringError};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::transactions::presentation::read_what;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::Fields;
use crate::shared::types::schema::{Clash, Completed, Missing, Saved, Wrong};
use crate::shared::utils::repeat::FREQUENCIES;

impl From<RecurringError> for Failure {
    fn from(error: RecurringError) -> Self {
        let status = match error {
            RecurringError::NotFound => 404,
            RecurringError::InThePast => 400,
        };
        Self::told(status, error.to_string())
    }
}

fn read(fields: &Fields) -> Result<Recurring, Failure> {
    let (what, date) = read_what(fields)?;
    Ok(Recurring {
        what,
        date,
        frequency: fields.one_of("frequency", &FREQUENCIES, "Elige cada cuánto se repite.")?,
        active: fields.yes_or_no("active")?,
    })
}

#[utoipa::path(
    get,
    path = "/api/recurring",
    tag = "Movimientos que se repiten",
    summary = "Ver todos",
    responses((status = 200, body = [schemas::Recurring]))
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller).await
}

#[utoipa::path(
    get,
    path = "/api/recurring/{id}",
    tag = "Movimientos que se repiten",
    summary = "Ver uno que se repite",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Recurring), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::get(caller, id).await
}

#[utoipa::path(
    post,
    path = "/api/recurring",
    tag = "Movimientos que se repiten",
    summary = "Crear uno que se repite",
    request_body = schemas::NewRecurring,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    application::create(caller, &id, &read(&fields)?).await?;
    saved(&id)
}

#[utoipa::path(
    put,
    path = "/api/recurring/{id}",
    tag = "Movimientos que se repiten",
    summary = "Cambiar uno que se repite",
    params(("id" = String, Path)),
    request_body = schemas::RecurringInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let rule = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &rule).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/recurring/{id}",
    tag = "Movimientos que se repiten",
    summary = "Eliminar uno que se repite",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}

/// What the app asks for when it opens, with the contributions of the pockets.
#[utoipa::path(
    post,
    path = "/api/pocket-schedule",
    tag = "Movimientos que se repiten",
    summary = "Registrar lo que ya tenía fecha",
    description = "Los movimientos que se repiten y los aportes del mes. Se puede pedir en cualquier momento.",
    responses((status = 200, body = schemas::Made))
)]
pub async fn run<D: Database>(caller: &Caller<'_, D>) -> Answer {
    Ok(json!({ "made": application::run(caller).await? }))
}
