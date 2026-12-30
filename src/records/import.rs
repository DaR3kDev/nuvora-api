//! Movements read from a file.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::done;
use super::transactions::What;
use crate::auth::hex;
use crate::caller::{Answer, Caller};
use crate::db::Database;
use crate::fields::{Fields, Whole};
use crate::http::Failure;
use crate::{mine, owner};

const MAX_ROWS: usize = 150;

const COPY: Whole = Whole {
    min: 0,
    max: 5000,
    not_whole: "Uno de los movimientos no se puede leer.",
    small: "Uno de los movimientos no se puede leer.",
    large: "Uno de los movimientos no se puede leer.",
};

#[derive(Serialize)]
struct Imported {
    id: String,
    #[serde(flatten)]
    what: What,
    date: String,
}

impl Imported {
    /// The same row always gets the same id: importing a file again does not repeat its movements.
    /// `copy` tells apart the ones of the same file that are identical.
    fn new(user: &str, what: What, date: String, copy: i64) -> Self {
        let What {
            account_id,
            r#type,
            amount,
            note,
            ..
        } = &what;
        let text = json!([user, account_id, r#type, amount, date, note, copy]).to_string();
        let id = format!("import_{}", hex(&Sha256::digest(text)));
        Self { id, what, date }
    }
}

/// Adds movements that already happened. Incomes are not shared out among the pockets: that money
/// was spent or saved long ago.
pub async fn add<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let rows = Fields::read(caller.request)?
        .list("rows", "No hay movimientos para importar.")?
        .iter()
        .map(|row| {
            let (what, date) = What::read(row)?;
            Ok((what, date, row.whole("copy", &COPY)?))
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    if rows.len() > MAX_ROWS {
        return Err(Failure::told(
            400,
            format!("Se importan máximo {MAX_ROWS} movimientos a la vez."),
        ));
    }
    let ids = caller
        .change(async |change| {
            let who = change.who;
            let own = change
                .read(vec![
                    mine!(who, ["SELECT ", owner!()]),
                    mine!(
                        who,
                        ["SELECT id FROM accounts WHERE archived = 0 AND user_id = ", owner!()]
                    ),
                    mine!(
                        who,
                        ["SELECT id, type FROM categories WHERE user_id = ", owner!()]
                    ),
                ])
                .await?;
            let accounts = own[1]
                .iter()
                .map(|row| row.text(0))
                .collect::<Result<HashSet<_>, _>>()?;
            let categories = own[2]
                .iter()
                .map(|row| Ok((row.text(0)?, row.text(1)?)))
                .collect::<Result<HashSet<_>, Failure>>()?;
            let is_there = |what: &What| {
                accounts.contains(what.account_id.as_str())
                    && categories.contains(&(what.category_id.as_str(), what.r#type))
            };
            if !rows.iter().all(|(what, ..)| is_there(what)) {
                return Err(Failure::said(
                    400,
                    "Una cuenta o categoría ya no está disponible. Vuelve a elegirlas.",
                ));
            }
            let user = own[0][0].text(0)?;
            let movements: Vec<Imported> = rows
                .into_iter()
                .map(|(what, date, copy)| Imported::new(user, what, date, copy))
                .collect();
            let insert = mine!(
                who,
                [
                    "INSERT INTO transactions (id, user_id, type, amount, account_id, category_id, note, date)
                     SELECT value ->> 'id', ", owner!(), ", value ->> 'type', value ->> 'amount', value ->> 'accountId',
                       value ->> 'categoryId', value ->> 'note', value ->> 'date'
                     FROM json_each(?3) WHERE true ON CONFLICT DO NOTHING RETURNING id"
                ],
                &json!(movements).to_string()
            );
            Ok(change.read(vec![insert]).await?.remove(0))
        })
        .await?;
    let ids = ids
        .iter()
        .map(|row| row.text(0))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "ids": ids }))
}

/// Takes back the ones that an import just added.
pub async fn undo<D: Database>(caller: &Caller<'_, D>) -> Answer {
    const WRONG: &str = "No hay nada para deshacer.";
    let ids = Fields::read(caller.request)?.texts("ids", WRONG)?;
    let are_imported = ids.iter().all(|id| id.starts_with("import_"));
    if !(1..=MAX_ROWS).contains(&ids.len()) || !are_imported {
        return Err(Failure::said(400, WRONG));
    }
    let delete = mine!(
        caller.who,
        [
            "DELETE FROM transactions WHERE user_id = ",
            owner!(),
            " AND id IN (SELECT value FROM json_each(?3))"
        ],
        &json!(ids).to_string()
    );
    caller.run(vec![delete]).await?;
    done()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_has_the_same_id_as_in_version_2() {
        let what = What {
            r#type: "expense",
            amount: 5000,
            category_id: "c".into(),
            account_id: "a".into(),
            note: "Pan \"de\" ñame\t☕\u{1}/".into(),
        };
        assert_eq!(
            Imported::new("u", what, "2026-01-02".into(), 1).id,
            "import_eccf42696119012265e8a926b2d4211bd2bf4705071ddc9d86a98e0762c88035"
        );
    }
}
