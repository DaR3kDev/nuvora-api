use serde_json::json;

use super::application;
use super::domain::{AccountError, Details, TYPES};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved, write};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::{Fields, Whole};
use crate::shared::types::money::MAX_AMOUNT;
use crate::shared::types::schema::{Clash, Completed, Missing, Saved, Wrong};
use crate::shared::utils::check_same;

impl From<AccountError> for Failure {
    fn from(error: AccountError) -> Self {
        let status = match error {
            AccountError::NotFound => 404,
            AccountError::LoneDay | AccountError::NotTheirs => 400,
            AccountError::CardWithPockets
            | AccountError::HasMoney
            | AccountError::HasOpenPockets
            | AccountError::Repeats
            | AccountError::InUse
            | AccountError::Archived(_) => 409,
        };
        Self::told(status, error.to_string())
    }
}

const INITIAL_BALANCE: Whole = Whole {
    min: -MAX_AMOUNT,
    max: MAX_AMOUNT,
    not_whole: "El saldo inicial debe ser un número entero.",
    small: "El saldo inicial es demasiado grande.",
    large: "El saldo inicial es demasiado grande.",
};
const CREDIT_LIMIT: Whole = Whole {
    min: 1,
    max: MAX_AMOUNT,
    not_whole: "El cupo debe ser un número entero.",
    small: "Escribe un cupo mayor que cero.",
    large: "El cupo es demasiado grande.",
};

const fn day_of_month(message: &'static str) -> Whole {
    Whole {
        min: 1,
        max: 31,
        not_whole: message,
        small: message,
        large: message,
    }
}

fn read(fields: &Fields) -> Result<Details, Failure> {
    let details = Details {
        name: fields.name("name", "Escribe un nombre para la cuenta.", 40)?,
        r#type: fields.one_of("type", &TYPES, "Elige un tipo de cuenta.")?,
        initial_balance: fields.whole("initialBalance", &INITIAL_BALANCE)?,
        credit_limit: fields.maybe_whole("creditLimit", &CREDIT_LIMIT)?,
        cutoff_day: fields.maybe_whole(
            "cutoffDay",
            &day_of_month("Escribe un día de corte entre 1 y 31."),
        )?,
        payment_day: fields.maybe_whole(
            "paymentDay",
            &day_of_month("Escribe un día de pago entre 1 y 31."),
        )?,
    };
    Ok(details.check()?)
}

#[utoipa::path(
    get,
    path = "/api/accounts",
    tag = "Cuentas",
    summary = "Ver todas",
    responses((status = 200, body = [schemas::Account]))
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    write(&application::list(caller).await?)
}

#[utoipa::path(
    get,
    path = "/api/accounts/{id}",
    tag = "Cuentas",
    summary = "Ver una cuenta",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Account), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    write(&application::get(caller, id).await?)
}

#[utoipa::path(
    post,
    path = "/api/accounts",
    tag = "Cuentas",
    summary = "Crear una cuenta",
    request_body = schemas::NewAccount,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let details = read(&fields)?;
    let account = application::create(caller, &id, &details).await?;
    check_same(&write(&account)?, &details)?;
    saved(&id)
}

#[utoipa::path(
    put,
    path = "/api/accounts/{id}",
    tag = "Cuentas",
    summary = "Cambiar una cuenta",
    params(("id" = String, Path)),
    request_body = schemas::AccountInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let details = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &details).await?;
    saved(id)
}

#[utoipa::path(
    put,
    path = "/api/accounts/{id}/status",
    tag = "Cuentas",
    summary = "Archivar o reactivar una cuenta",
    params(("id" = String, Path)),
    request_body = schemas::Archived,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn set_archived<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let archived = Fields::read(caller.request)?.yes_or_no("archived")?;
    application::set_archived(caller, id, archived).await?;
    saved(id)
}

#[utoipa::path(
    get,
    path = "/api/accounts/{id}/card",
    tag = "Cuentas",
    summary = "Qué pagar de una tarjeta de crédito",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::CardStatus), Missing)
)]
pub async fn card_status<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    Ok(json!({ "status": application::card_status(caller, id).await? }))
}

#[utoipa::path(
    delete,
    path = "/api/accounts/{id}",
    tag = "Cuentas",
    summary = "Eliminar una cuenta",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing, Clash)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}
