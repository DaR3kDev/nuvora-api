use serde::Serialize;

use super::{all, done, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, check_same};
use crate::http::Failure;
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Esa categoría ya no existe.");
const NO_PART: Failure = Failure::said(400, "Esa parte del salario ya no existe.");

/// They are saved: do not rename them.
const ICONS: &str =
    "home bills cart food transport health clothes pets fun other power water internet phone rent
repairs furniture laundry plants coffee snacks bread drinks sweets car motorbike bike fuel
parking travel hotel beach medicine dentist glasses gym sports beauty baby love friends gift
party donations streaming movies music books photos education tech jewelry subscriptions
shipping work savings cash investments sales bank card taxes insurance fruit meat fish milk
lunch restaurant smoking train boat luggage gas trash building appliances light paint garden
dogs cats doctor vaccine mind perfume shoes watch swimming running basketball art headphones
tickets toys bets supplies languages church christmas legal mail farm wallet coins";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Category {
    name: String,
    r#type: &'static str,
    icon: String,
    /// Part of the salary plan where its expenses count.
    salary_part_id: Option<String>,
}

impl Category {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let name = fields.name("name", "Escribe un nombre para la categoría.", 40)?;
        let r#type = fields.one_of(
            "type",
            &["income", "expense"],
            "Elige si es un gasto o un ingreso.",
        )?;
        let icon = fields.chosen("icon", "Elige un icono.")?;
        if !ICONS.split_whitespace().any(|known| known == icon) {
            return Err(Failure::said(400, "Elige un icono."));
        }
        let part = fields.maybe_text("salaryPartId", "Elige una parte del salario.")?;
        Ok(Self {
            name,
            r#type,
            icon,
            // Only expenses use up the salary.
            salary_part_id: part.filter(|_| r#type == "expense"),
        })
    }
}

const NAMES: [&str; 5] = ["id", "name", "type", "icon", "salaryPartId"];

macro_rules! select {
    () => {
        concat!(
            "SELECT id, name, type, icon, salary_part FROM categories WHERE user_id = ",
            owner!()
        )
    };
}

/// Whether the part in `?7` can be used: it is the user's, or there is none.
macro_rules! part_is_theirs {
    () => {
        concat!(
            "(?7 IS NULL OR EXISTS (SELECT 1 FROM salary_parts WHERE id = ?7 AND user_id = ",
            owner!(),
            "))"
        )
    };
}

macro_rules! is_unused {
    () => {
        "(NOT EXISTS (SELECT 1 FROM transactions WHERE category_id = ?3)
          AND NOT EXISTS (SELECT 1 FROM recurring_transactions WHERE category_id = ?3))"
    };
}

fn select_one(who: &Who, id: &str) -> Statement {
    mine!(who, [select!(), " AND id = ?3"], id)
}

fn select_part(who: &Who, part: Option<&String>) -> Statement {
    mine!(
        who,
        [
            "SELECT 1 WHERE ?3 IS NULL OR EXISTS (SELECT 1 FROM salary_parts WHERE id = ?3 AND user_id = ",
            owner!(),
            ")"
        ],
        part
    )
}

fn found(rows: &[Row]) -> Answer {
    Ok(rows.first().ok_or(NOT_FOUND)?.json(&NAMES))
}

pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let query = mine!(caller.who, [select!(), " ORDER BY name COLLATE NOCASE"]);
    Ok(all(&caller.run(vec![query]).await?[0], &NAMES))
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    found(&caller.run(vec![select_one(&caller.who, id)]).await?[0])
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let category = Category::read(&fields)?;
    let part = category.salary_part_id.as_ref();
    let answers = caller
        .run(vec![
            select_part(&caller.who, part),
            mine!(
                caller.who,
                [
                    "INSERT INTO categories (id, user_id, name, type, icon, salary_part)
                     SELECT ?3, user_id, ?4, ?5, ?6, ?7 FROM auth_sessions
                     WHERE token = ?1 AND expires_at > ?2 AND ",
                    part_is_theirs!(),
                    " ON CONFLICT DO NOTHING"
                ],
                &id,
                &category.name,
                category.r#type,
                &category.icon,
                part
            ),
            select_one(&caller.who, &id),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(NO_PART);
    }
    check_same(&found(&answers[2])?, &category)?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let category = Category::read(&Fields::read(caller.request)?)?;
    let part = category.salary_part_id.as_ref();
    let answers = caller
        .run(vec![
            select_part(&caller.who, part),
            // Changing the type of a used one would contradict its movements. An income has no budget.
            mine!(
                caller.who,
                [
                    "UPDATE categories SET name = ?4, type = ?5, icon = ?6, salary_part = ?7,
                       monthly_limit = CASE WHEN ?5 = 'income' THEN NULL ELSE monthly_limit END
                     WHERE id = ?3 AND user_id = ",
                    owner!(),
                    " AND ",
                    part_is_theirs!(),
                    " AND (type = ?5 OR ",
                    is_unused!(),
                    ") RETURNING id"
                ],
                id,
                &category.name,
                category.r#type,
                &category.icon,
                part
            ),
            select_one(&caller.who, id),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(NO_PART);
    }
    if answers[1].is_empty() {
        found(&answers[2])?;
        return Err(Failure::said(
            409,
            "No puedes cambiar el tipo: la categoría ya tiene movimientos.",
        ));
    }
    saved(id)
}

pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let answers = caller
        .run(vec![
            mine!(
                caller.who,
                [
                    "DELETE FROM categories WHERE id = ?3 AND user_id = ",
                    owner!(),
                    " AND ",
                    is_unused!(),
                    " RETURNING id"
                ],
                id
            ),
            select_one(&caller.who, id),
        ])
        .await?;
    if !answers[0].is_empty() {
        return done();
    }
    found(&answers[1])?;
    Err(Failure::said(
        409,
        "No se puede eliminar: la categoría tiene movimientos.",
    ))
}
