use super::application;
use super::domain::{KINDS, Part, Plan, PlanError};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, write};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::Fields;
use crate::shared::types::schema::{Clash, Completed, OfMonth, Wrong};

impl From<PlanError> for Failure {
    fn from(error: PlanError) -> Self {
        let status = match error {
            PlanError::PartOfAnother => 409,
            _ => 400,
        };
        Self::told(status, error.to_string())
    }
}

fn read_part(fields: &Fields) -> Result<Part, Failure> {
    Ok(Part {
        id: fields.uuid("id", "Falta el identificador de la parte.")?,
        name: fields.name("name", "Escribe un nombre.", 30)?,
        percent: fields.percent("percent", 1)?,
        kind: fields
            .one_of("kind", &KINDS, "Elige si es para gastar o para ahorrar.")?
            .into(),
        category_ids: fields.texts("categoryIds", "Elige las categorías de la parte.")?,
        pocket_id: fields.maybe_text("pocketId", "Elige una cajita.")?,
    })
}

fn read(fields: &Fields) -> Result<Plan, Failure> {
    let plan = Plan {
        salary: fields.amount_or_none("salary")?,
        parts: fields
            .list("parts", "Agrega al menos una parte.")?
            .iter()
            .map(read_part)
            .collect::<Result<_, _>>()?,
    };
    Ok(plan.check()?)
}

#[utoipa::path(
    get,
    path = "/api/salary-plan",
    tag = "Presupuestos y salario",
    summary = "Ver el plan de salario y cómo va un mes",
    params(OfMonth),
    responses((status = 200, body = schemas::SalaryMonth), Wrong)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    write(&application::get(caller, caller.month()?).await?)
}

#[utoipa::path(
    put,
    path = "/api/salary-plan",
    tag = "Presupuestos y salario",
    summary = "Guardar el plan de salario",
    description = "Reemplaza el plan completo.",
    request_body = schemas::SalaryPlanInput,
    responses((status = 200, body = Completed), Wrong, Clash)
)]
pub async fn save<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let plan = read(&Fields::read(caller.request)?)?;
    application::save(caller, &plan).await?;
    done()
}

#[utoipa::path(
    delete,
    path = "/api/salary-plan",
    tag = "Presupuestos y salario",
    summary = "Quitar el plan de salario",
    responses((status = 200, body = Completed))
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::remove(caller).await?;
    done()
}
