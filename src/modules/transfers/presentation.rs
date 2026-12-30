use super::application;
use super::domain::{Transfer, TransferError};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::Fields;
use crate::shared::types::schema::{Clash, Completed, Missing, OfMonth, Saved, Wrong};

impl From<TransferError> for Failure {
    fn from(error: TransferError) -> Self {
        let status = match error {
            TransferError::NotFound => 404,
            TransferError::SameAccount => 400,
            TransferError::HeldByPockets { .. } => 409,
        };
        Self::told(status, error.to_string())
    }
}

fn read(fields: &Fields) -> Result<Transfer, Failure> {
    let transfer = Transfer {
        amount: fields.amount("amount")?,
        from_account_id: fields.chosen("fromAccountId", "Elige de qué cuenta sale.")?,
        to_account_id: fields.chosen("toAccountId", "Elige a qué cuenta llega.")?,
        date: fields.date()?,
        note: fields.note()?,
    };
    Ok(transfer.check()?)
}

#[utoipa::path(
    get,
    path = "/api/transfers",
    tag = "Transferencias",
    summary = "Ver las de un mes",
    params(OfMonth),
    responses((status = 200, body = [schemas::Transfer]), Wrong)
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller, caller.month()?).await
}

#[utoipa::path(
    get,
    path = "/api/transfers/{id}",
    tag = "Transferencias",
    summary = "Ver una transferencia",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Transfer), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::get(caller, id).await
}

#[utoipa::path(
    post,
    path = "/api/transfers",
    tag = "Transferencias",
    summary = "Crear una transferencia",
    request_body = schemas::NewTransfer,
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
    path = "/api/transfers/{id}",
    tag = "Transferencias",
    summary = "Cambiar una transferencia",
    params(("id" = String, Path)),
    request_body = schemas::TransferInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let transfer = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &transfer).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/transfers/{id}",
    tag = "Transferencias",
    summary = "Eliminar una transferencia",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing, Clash)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}
