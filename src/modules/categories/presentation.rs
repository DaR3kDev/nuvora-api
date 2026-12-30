use super::application;
use super::domain::{Category, CategoryError, TYPES};
use super::schemas;
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::Failure;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::Fields;
use crate::shared::types::schema::{Clash, Completed, Missing, Saved, Wrong};

impl From<CategoryError> for Failure {
    fn from(error: CategoryError) -> Self {
        let status = match error {
            CategoryError::NotFound => 404,
            CategoryError::UnknownIcon | CategoryError::NoSalaryPart => 400,
            CategoryError::TypeInUse | CategoryError::InUse => 409,
        };
        Self::told(status, error.to_string())
    }
}

fn read(fields: &Fields) -> Result<Category, Failure> {
    let category = Category {
        name: fields.name("name", "Escribe un nombre para la categoría.", 40)?,
        r#type: fields.one_of("type", &TYPES, "Elige si es un gasto o un ingreso.")?,
        icon: fields.chosen("icon", "Elige un icono.")?,
        salary_part_id: fields.maybe_text("salaryPartId", "Elige una parte del salario.")?,
    };
    Ok(category.check()?)
}

#[utoipa::path(
    get,
    path = "/api/categories",
    tag = "Categorías",
    summary = "Ver todas",
    responses((status = 200, body = [schemas::Category]))
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller).await
}

#[utoipa::path(
    get,
    path = "/api/categories/{id}",
    tag = "Categorías",
    summary = "Ver una categoría",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Category), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::get(caller, id).await
}

#[utoipa::path(
    post,
    path = "/api/categories",
    tag = "Categorías",
    summary = "Crear una categoría",
    request_body = schemas::NewCategory,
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
    path = "/api/categories/{id}",
    tag = "Categorías",
    summary = "Cambiar una categoría",
    params(("id" = String, Path)),
    request_body = schemas::CategoryInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let category = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &category).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/categories/{id}",
    tag = "Categorías",
    summary = "Eliminar una categoría",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing, Clash)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}
