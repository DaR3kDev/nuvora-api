//! How the salary is shared out. How it is going is in `reports::salary_month`.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::json;

use super::done;
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Statement};
use crate::fields::Fields;
use crate::http::Failure;
use crate::rules::percent::{format_percent, sum_percents, to_json};
use crate::{mine, owner};

const MAX_PARTS: usize = 10;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    id: String,
    name: String,
    #[serde(serialize_with = "to_json")]
    percent: f64,
    /// `spend` is a limit not to go over. `save` is a goal to reach.
    kind: &'static str,
    /// Expense categories that count in this part.
    category_ids: Vec<String>,
    /// Pocket that counts in a `save` part.
    pocket_id: Option<String>,
}

impl Part {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        Ok(Self {
            id: fields.uuid("id", "Falta el identificador de la parte.")?,
            name: fields.name("name", "Escribe un nombre.", 30)?,
            percent: fields.percent("percent", 1)?,
            kind: fields.one_of(
                "kind",
                &["spend", "save"],
                "Elige si es para gastar o para ahorrar.",
            )?,
            category_ids: fields.texts("categoryIds", "Elige las categorías de la parte.")?,
            pocket_id: fields.maybe_text("pocketId", "Elige una cajita.")?,
        })
    }
}

fn has_repeated<T: Eq + std::hash::Hash>(values: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    values.into_iter().any(|value| !seen.insert(value))
}

/// What the parts get wrong together, although each one is right.
fn check_together(parts: &[Part]) -> Result<(), Failure> {
    if parts.is_empty() {
        return Err(Failure::said(400, "Agrega al menos una parte."));
    }
    if parts.len() > MAX_PARTS {
        return Err(Failure::told(
            400,
            format!("Puedes tener máximo {MAX_PARTS} partes."),
        ));
    }
    let total = sum_percents(parts.iter().map(|part| part.percent));
    if total > 100.0 {
        let total = format_percent(total);
        return Err(Failure::told(
            400,
            format!("Las partes suman {total} %. El máximo es 100 %."),
        ));
    }
    let problem = if has_repeated(parts.iter().map(|part| part.name.to_lowercase())) {
        "Hay dos partes con el mismo nombre."
    } else if has_repeated(parts.iter().map(|part| &part.id)) {
        "Hay una parte repetida."
    } else if has_repeated(parts.iter().flat_map(|part| &part.category_ids)) {
        "Una categoría solo puede estar en una parte."
    } else if has_repeated(parts.iter().filter_map(|part| part.pocket_id.as_ref())) {
        "Una cajita solo puede estar en una parte."
    } else {
        return Ok(());
    };
    Err(Failure::said(400, problem))
}

fn clear_parts(who: &Who) -> [Statement; 2] {
    [
        mine!(
            who,
            [
                "UPDATE categories SET salary_part = NULL WHERE salary_part IS NOT NULL AND user_id = ",
                owner!()
            ]
        ),
        mine!(who, ["DELETE FROM salary_parts WHERE user_id = ", owner!()]),
    ]
}

/// Replaces the whole plan: its parts and which categories count in each.
pub async fn save<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    // Without a fixed salary, it shares out the income of each month.
    let salary = fields.amount_or_none("salary")?;
    let mut parts = fields
        .list("parts", "Agrega al menos una parte.")?
        .iter()
        .map(Part::read)
        .collect::<Result<Vec<_>, _>>()?;
    check_together(&parts)?;
    for part in &mut parts {
        // Only savings count the money of a pocket.
        if part.kind == "spend" {
            part.pocket_id = None;
        }
    }
    let categories: Vec<_> = parts.iter().flat_map(|part| &part.category_ids).collect();
    let pockets: Vec<_> = parts
        .iter()
        .filter_map(|part| part.pocket_id.as_ref())
        .collect();
    let text = json!(parts).to_string();
    caller
        .change(async |change| {
            let who = change.who;
            // The ones of other users are missing.
            let answers = change
                .read(vec![
                    mine!(
                        who,
                        [
                            "SELECT id FROM categories WHERE type = 'expense' AND user_id = ", owner!(),
                            " AND id IN (SELECT value FROM json_each(?3))"
                        ],
                        &json!(categories).to_string()
                    ),
                    mine!(
                        who,
                        ["SELECT id FROM pockets WHERE user_id = ", owner!(), " AND id IN (SELECT value FROM json_each(?3))"],
                        &json!(pockets).to_string()
                    ),
                    mine!(
                        who,
                        [
                            "SELECT id FROM salary_parts WHERE user_id <> ", owner!(),
                            " AND id IN (SELECT value ->> 'id' FROM json_each(?3))"
                        ],
                        &text
                    ),
                ])
                .await?;
            if answers[0].len() < categories.len() {
                return Err(Failure::said(400, "Una de las categorías ya no existe."));
            }
            if answers[1].len() < pockets.len() {
                return Err(Failure::said(400, "Una de las cajitas ya no existe."));
            }
            if !answers[2].is_empty() {
                return Err(Failure::said(409, "No se pudo guardar esa parte."));
            }
            change.write(mine!(
                who,
                [
                    "INSERT INTO salary_plans (user_id, salary) VALUES (", owner!(), ", ?3)
                     ON CONFLICT (user_id) DO UPDATE SET salary = ?3"
                ],
                salary
            ));
            clear_parts(who).into_iter().for_each(|one| change.write(one));
            change.write(mine!(
                who,
                [
                    "INSERT INTO salary_parts (id, user_id, name, percent, kind, pocket_id, position)
                     SELECT value ->> 'id', ", owner!(), ", value ->> 'name', value ->> 'percent', value ->> 'kind',
                       value ->> 'pocketId', key FROM json_each(?3)"
                ],
                &text
            ));
            change.write(mine!(
                who,
                [
                    "UPDATE categories SET salary_part = chosen.part FROM (
                       SELECT part.value ->> 'id' AS part, category.value AS category
                       FROM json_each(?3) part, json_each(part.value, '$.categoryIds') category
                     ) chosen WHERE categories.id = chosen.category AND categories.user_id = ", owner!()
                ],
                &text
            ));
            Ok(())
        })
        .await?;
    done()
}

pub async fn remove<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let mut statements = clear_parts(&caller.who).to_vec();
    statements.push(mine!(
        caller.who,
        ["DELETE FROM salary_plans WHERE user_id = ", owner!()]
    ));
    caller.run(statements).await?;
    done()
}
