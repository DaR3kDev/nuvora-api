use super::application;
use super::domain::BudgetError;
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::{Fields, Whole};
use crate::shared::types::money::MAX_AMOUNT;
use crate::shared::types::schema::{Completed, Missing, OfMonth, Saved, Wrong};

impl From<BudgetError> for Failure {
    fn from(error: BudgetError) -> Self {
        Self::told(404, error.to_string())
    }
}

const LIMIT: Whole = Whole {
    min: 1,
    max: MAX_AMOUNT,
    not_whole: "El tope debe ser un número entero.",
    small: "Escribe un tope mayor que cero.",
    large: "El tope es demasiado grande.",
};

#[utoipa::path(
    get,
    path = "/api/budgets",
    tag = "Presupuestos y salario",
    summary = "Ver los presupuestos de un mes",
    params(OfMonth),
    responses((status = 200, body = [schemas::Budget]), Wrong)
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller, caller.month()?).await
}

#[utoipa::path(
    put,
    path = "/api/budgets/{id}",
    tag = "Presupuestos y salario",
    summary = "Poner el tope de una categoría",
    params(("id" = String, Path)),
    request_body = schemas::BudgetInput,
    responses((status = 200, body = Saved), Wrong, Missing)
)]
pub async fn save<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let limit = Fields::read(caller.request)?.whole("limit", &LIMIT)?;
    application::set_limit(caller, id, Some(limit)).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/budgets/{id}",
    tag = "Presupuestos y salario",
    summary = "Quitar el tope de una categoría",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::set_limit(caller, id, None).await?;
    done()
}
