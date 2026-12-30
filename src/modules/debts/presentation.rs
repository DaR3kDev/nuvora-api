use super::application;
use super::domain::{Debt, DebtError, KINDS, Payment};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::Fields;
use crate::shared::types::schema::{Clash, Completed, Missing, Saved, Wrong};

impl From<DebtError> for Failure {
    fn from(error: DebtError) -> Self {
        let status = match error {
            DebtError::NotFound | DebtError::PaymentNotFound => 404,
            DebtError::DueBeforeDate => 400,
            DebtError::PaidTooMuch { .. } => 409,
        };
        Self::told(status, error.to_string())
    }
}

const MISSING_DAY: &str = "Escribe la fecha.";
const WRONG_DAY: &str = "Escribe la fecha como AAAA-MM-DD.";

fn read_account(fields: &Fields) -> Result<Option<String>, Failure> {
    fields.chosen_or_none("accountId", "Elige una cuenta.")
}

fn read(fields: &Fields) -> Result<Debt, Failure> {
    let debt = Debt {
        kind: fields.one_of("kind", &KINDS, "Elige si debes o te deben.")?,
        person: fields.name("person", "Escribe con quién es la deuda.", 40)?,
        amount: fields.amount("amount")?,
        account_id: read_account(fields)?,
        date: fields.day("date", MISSING_DAY, WRONG_DAY)?,
        due_date: fields.day_or_none("dueDate", MISSING_DAY, WRONG_DAY)?,
        note: fields.note()?,
    };
    Ok(debt.check()?)
}

fn read_payment(fields: &Fields) -> Result<Payment, Failure> {
    Ok(Payment {
        amount: fields.amount("amount")?,
        account_id: read_account(fields)?,
        date: fields.day("date", MISSING_DAY, WRONG_DAY)?,
    })
}

#[utoipa::path(
    get,
    path = "/api/debts",
    tag = "Deudas",
    summary = "Ver todas",
    responses((status = 200, body = [schemas::Debt]))
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller).await
}

#[utoipa::path(
    post,
    path = "/api/debts",
    tag = "Deudas",
    summary = "Crear una deuda",
    request_body = schemas::NewDebt,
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
    path = "/api/debts/{id}",
    tag = "Deudas",
    summary = "Cambiar una deuda",
    params(("id" = String, Path)),
    request_body = schemas::DebtInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let debt = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &debt).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/debts/{id}",
    tag = "Deudas",
    summary = "Eliminar una deuda",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}

#[utoipa::path(
    post,
    path = "/api/debts/{id}/payments",
    tag = "Deudas",
    summary = "Registrar un abono",
    params(("id" = String, Path)),
    request_body = schemas::NewPayment,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn add_payment<D: Database>(caller: &Caller<'_, D>, debt_id: &str) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    application::add_payment(caller, debt_id, &id, &read_payment(&fields)?).await?;
    saved(&id)
}

#[utoipa::path(
    put,
    path = "/api/debts/{id}/payments/{payment}",
    tag = "Deudas",
    summary = "Cambiar un abono",
    params(("id" = String, Path), ("payment" = String, Path)),
    request_body = schemas::PaymentInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update_payment<D: Database>(
    caller: &Caller<'_, D>,
    debt_id: &str,
    id: &str,
) -> Answer {
    let payment = read_payment(&Fields::read(caller.request)?)?;
    application::update_payment(caller, debt_id, id, &payment).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/debts/{id}/payments/{payment}",
    tag = "Deudas",
    summary = "Eliminar un abono",
    params(("id" = String, Path), ("payment" = String, Path)),
    responses((status = 200, body = Completed), Missing)
)]
pub async fn remove_payment<D: Database>(
    caller: &Caller<'_, D>,
    debt_id: &str,
    id: &str,
) -> Answer {
    application::remove_payment(caller, debt_id, id).await?;
    done()
}
