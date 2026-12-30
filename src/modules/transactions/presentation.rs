use serde_json::json;

use super::application;
use super::domain::{ImportRow, TYPES, Transaction, TransactionError, What};
use super::schemas;
use super::search::{KINDS, Search, words_of};
use crate::infrastructure::database::Database;
use crate::modules::{done, saved};
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::types::fields::{Fields, Whole};
use crate::shared::types::schema::{Clash, Completed, Missing, OfMonth, Saved, Wrong};
use crate::shared::utils::is_day;
use crate::shared::utils::length::is_at_most;
use crate::shared::{Failure, Request};

impl From<TransactionError> for Failure {
    fn from(error: TransactionError) -> Self {
        let status = match error {
            TransactionError::NotFound => 404,
            TransactionError::WrongCategory
            | TransactionError::TooManyRows
            | TransactionError::NotAvailable
            | TransactionError::NothingToUndo => 400,
        };
        Self::told(status, error.to_string())
    }
}

const INSTALLMENTS: Whole = Whole {
    min: 1,
    max: 48,
    not_whole: "Las cuotas deben ser un número entero.",
    small: "Elige al menos una cuota.",
    large: "Puedes elegir máximo 48 cuotas.",
};

const COPY: Whole = Whole {
    min: 0,
    max: 5000,
    not_whole: "Uno de los movimientos no se puede leer.",
    small: "Uno de los movimientos no se puede leer.",
    large: "Uno de los movimientos no se puede leer.",
};

/// And its date.
pub fn read_what(fields: &Fields) -> Result<(What, String), Failure> {
    let r#type = fields.one_of("type", &TYPES, "Elige si es un gasto o un ingreso.")?;
    let amount = fields.amount("amount")?;
    let category_id = fields.chosen("categoryId", "Elige una categoría.")?;
    let account_id = fields.chosen("accountId", "Elige una cuenta.")?;
    let date = fields.date()?;
    let what = What {
        r#type,
        amount,
        category_id,
        account_id,
        note: fields.note()?,
    };
    Ok((what, date))
}

fn read(fields: &Fields) -> Result<Transaction, Failure> {
    let (what, date) = read_what(fields)?;
    Ok(Transaction {
        what,
        date,
        installments: match fields.maybe_whole("installments", &INSTALLMENTS)? {
            Some(None) => return Err(Failure::said(400, INSTALLMENTS.not_whole)),
            other => other.flatten(),
        },
    })
}

fn read_row(fields: &Fields) -> Result<ImportRow, Failure> {
    let (what, date) = read_what(fields)?;
    Ok(ImportRow {
        what,
        date,
        copy: fields.whole("copy", &COPY)?,
    })
}

/// The filters as they come in the address, and the text.
fn read_search(request: &Request) -> Result<Search, Failure> {
    let text = request.asked("text").unwrap_or_default();
    let text = text.trim();
    if !is_at_most(text, 60) {
        return Err(Failure::said(400, "Busca con menos de 60 caracteres."));
    }
    let kind = match request.asked("kind") {
        None => None,
        Some(kind) => Some(
            *KINDS
                .iter()
                .find(|known| **known == kind)
                .ok_or(Failure::said(400, "Ese tipo de movimiento no existe."))?,
        ),
    };
    let day = |name: &str| match request.asked(name) {
        Some(day) if !is_day(&day) => Err(Failure::said(400, "Escribe la fecha como AAAA-MM-DD.")),
        day => Ok(day),
    };
    let amount = |name: &str| match request.asked(name).map(|text| text.trim().parse::<i64>()) {
        None => Ok(None),
        Some(Ok(amount)) if amount >= 0 => Ok(Some(amount)),
        Some(Ok(_)) => Err(Failure::said(400, "Escribe un valor válido.")),
        Some(Err(_)) => Err(Failure::said(400, "Escribe un valor entero.")),
    };
    let search = Search {
        words: words_of(text),
        kind,
        from: day("from")?,
        to: day("to")?,
        min: amount("min")?,
        max: amount("max")?,
    };
    if search.asks_nothing() {
        return Err(Failure::said(400, "Escribe qué quieres buscar."));
    }
    Ok(search)
}

#[utoipa::path(
    get,
    path = "/api/transactions",
    tag = "Movimientos",
    summary = "Ver los de un mes",
    params(OfMonth),
    responses((status = 200, body = [schemas::Transaction]), Wrong)
)]
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::list(caller, caller.month()?).await
}

#[utoipa::path(
    get,
    path = "/api/transactions/{id}",
    tag = "Movimientos",
    summary = "Ver un movimiento",
    params(("id" = String, Path)),
    responses((status = 200, body = schemas::Transaction), Missing)
)]
pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::get(caller, id).await
}

#[utoipa::path(
    get,
    path = "/api/transactions/search",
    tag = "Movimientos",
    summary = "Buscar en todos los meses",
    description = "Hace falta al menos un filtro.",
    params(schemas::Filters),
    responses((status = 200, body = schemas::Found), Wrong)
)]
pub async fn search<D: Database>(caller: &Caller<'_, D>) -> Answer {
    application::search(caller, &read_search(caller.request)?).await
}

#[utoipa::path(
    post,
    path = "/api/transactions",
    tag = "Movimientos",
    summary = "Crear un movimiento",
    request_body = schemas::NewTransaction,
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
    path = "/api/transactions/{id}",
    tag = "Movimientos",
    summary = "Cambiar un movimiento",
    params(("id" = String, Path)),
    request_body = schemas::TransactionInput,
    responses((status = 200, body = Saved), Wrong, Missing, Clash)
)]
pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let transaction = read(&Fields::read(caller.request)?)?;
    application::update(caller, id, &transaction).await?;
    saved(id)
}

#[utoipa::path(
    delete,
    path = "/api/transactions/{id}",
    tag = "Movimientos",
    summary = "Eliminar un movimiento",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Missing)
)]
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    application::remove(caller, id).await?;
    done()
}

/// Movements read from a file.
#[utoipa::path(
    post,
    path = "/api/import",
    tag = "Movimientos",
    summary = "Importar movimientos de un archivo",
    description = "Importar otra vez las mismas filas no las repite.",
    request_body = schemas::Import,
    responses((status = 200, body = schemas::Imported), Wrong)
)]
pub async fn import<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let rows = Fields::read(caller.request)?
        .list("rows", "No hay movimientos para importar.")?
        .iter()
        .map(read_row)
        .collect::<Result<_, _>>()?;
    Ok(json!({ "ids": application::import(caller, rows).await? }))
}

#[utoipa::path(
    post,
    path = "/api/import/undo",
    tag = "Movimientos",
    summary = "Deshacer una importación",
    request_body = schemas::UndoneImport,
    responses((status = 200, body = Completed), Wrong)
)]
pub async fn undo_import<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let ids = Fields::read(caller.request)?.texts("ids", "No hay nada para deshacer.")?;
    application::undo_import(caller, &ids).await?;
    done()
}
