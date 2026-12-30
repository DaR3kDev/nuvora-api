use super::application;
use super::domain::{MOVEMENTS, Movement, Pocket, PocketError, STATUSES};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::{Fields, Whole};
use crate::shared::types::schema::{Clash, Completed, Missing, Saved, Wrong};

impl From<PocketError> for Failure {
    fn from(error: PocketError) -> Self {
        let status = match error {
            PocketError::NotFound => 404,
            PocketError::MissingAutoDay
            | PocketError::MissingAutoAmount
            | PocketError::OnCard
            | PocketError::SamePocket => 400,
            PocketError::TooMuchIncome { .. }
            | PocketError::AnotherAccount
            | PocketError::HasMoney
            | PocketError::HasHistory
            | PocketError::Closed(_)
            | PocketError::NotEnough { .. }
            | PocketError::NotAvailable(_)
            | PocketError::DifferentAccounts => 409,
        };
        Self::told(status, error.to_string())
    }
}

/// Up to 28 so that every month has the day.
const AUTO_DAY: Whole = Whole {
    min: 1,
    max: 28,
    not_whole: "Escribe un día entre 1 y 28.",
    small: "Escribe un día entre 1 y 28.",
    large: "Escribe un día entre 1 y 28.",
};
const DEADLINE: &str = "Escribe la fecha como AAAA-MM-DD, por ejemplo 2026-12-31.";
const LONG: &str = "La descripción admite máximo 200 caracteres.";

fn read(fields: &Fields) -> Result<Pocket, Failure> {
    let pocket = Pocket {
        name: fields.name("name", "Escribe un nombre para la cajita.", 40)?,
        description: fields.text("description", 200, LONG)?,
        account_id: fields.chosen("accountId", "Elige una cuenta.")?,
        goal_amount: fields.amount_or_none("goalAmount")?,
        deadline: fields.day_or_none("deadline", DEADLINE, DEADLINE)?,
        auto_amount: fields.amount_or_none("autoAmount")?,
        auto_day: fields.whole_or_none("autoDay", &AUTO_DAY)?,
        income_percent: fields.percent("incomePercent", 0)?,
    };
    Ok(pocket.check()?)
}

fn read_movement(fields: &Fields) -> Result<Movement, Failure> {
    let wrong = "Elige si aportas, retiras o trasladas.";
    let r#type = fields.one_of("type", &MOVEMENTS, wrong)?;
    let pocket = |key: &str, is_used: bool| {
        is_used
            .then(|| fields.chosen(key, "Elige una cajita."))
            .transpose()
    };
    Ok(Movement {
        r#type,
        from_pocket_id: pocket("fromPocketId", r#type != "deposit")?,
        to_pocket_id: pocket("toPocketId", r#type != "withdrawal")?,
        amount: fields.amount("amount")?,
        note: fields.note()?,
    })
}

#[utoipa::path(
    get,
    path = "/api/pockets",
    tag = "Cajitas",
    summary = "Ver todas",
    responses((status = 200, body = [schemas::Pocket]))
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller).await
}

#[utoipa::path(
    get,
    path = "/api/pockets/{id}",
    tag = "Cajitas",
    summary = "Ver una cajita",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Pocket), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::get(caller, id).await
}

#[utoipa::path(
    post,
    path = "/api/pockets",
    tag = "Cajitas",
    summary = "Crear una cajita",
    request_body = schemas::NewPocket,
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
    path = "/api/pockets/{id}",
    tag = "Cajitas",
    summary = "Cambiar una cajita",
    params(("id" = String, Path)),
    request_body = schemas::PocketInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let pocket = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &pocket).await?;
    saved(id)
}

#[utoipa::path(
    put,
    path = "/api/pockets/{id}/status",
    tag = "Cajitas",
    summary = "Cambiar el estado de una cajita",
    params(("id" = String, Path)),
    request_body = schemas::PocketStatus,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn set_status<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let fields = Fields::read(caller.request)?;
    let status = fields.one_of("status", &STATUSES, "Elige un estado válido.")?;
    application::set_status(caller, id, status).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/pockets/{id}",
    tag = "Cajitas",
    summary = "Eliminar una cajita",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing, Clash)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}

#[utoipa::path(
    get,
    path = "/api/pockets/{id}/movements",
    tag = "Cajitas",
    summary = "Ver lo que entró y salió",
    params(("id" = String, Path)),
    responses((status = 200, body = [schemas::PocketMovement]), Missing)
)]
pub async fn movements<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::movements(caller, id).await
}

#[utoipa::path(
    post,
    path = "/api/pocket-movements",
    tag = "Cajitas",
    summary = "Aportar, retirar o trasladar",
    request_body = schemas::NewPocketMovement,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn move_money<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    application::move_money(caller, &id, &read_movement(&fields)?).await?;
    saved(&id)
}
