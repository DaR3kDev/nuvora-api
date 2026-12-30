use serde::Serialize;
use serde_json::{Value, json};

use super::income::{Income, share_out, take_back};
use super::search::Search;
use super::{all, asked_month, done, open_accounts, saved, transfers};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, Whole, check_same};
use crate::http::Failure;
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Ese movimiento ya no existe.");
const MAX_FOUND: usize = 100;

const INSTALLMENTS: Whole = Whole {
    min: 1,
    max: 48,
    not_whole: "Las cuotas deben ser un número entero.",
    small: "Elige al menos una cuota.",
    large: "Puedes elegir máximo 48 cuotas.",
};

/// What a movement and one that repeats have in common.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct What {
    /// The sign of the amount comes from it.
    pub r#type: &'static str,
    pub amount: i64,
    pub category_id: String,
    pub account_id: String,
    pub note: String,
}

impl What {
    /// And its date.
    pub fn read(fields: &Fields) -> Result<(Self, String), Failure> {
        let r#type = fields.one_of(
            "type",
            &["income", "expense"],
            "Elige si es un gasto o un ingreso.",
        )?;
        let amount = fields.amount("amount")?;
        let category_id = fields.chosen("categoryId", "Elige una categoría.")?;
        let account_id = fields.chosen("accountId", "Elige una cuenta.")?;
        let date = fields.date()?;
        let what = Self {
            r#type,
            amount,
            category_id,
            account_id,
            note: fields.note()?,
        };
        Ok((what, date))
    }

    /// The category must be the user's, and of the same type.
    pub fn select_category(&self, who: &Who) -> Statement {
        mine!(
            who,
            [
                "SELECT 1 FROM categories WHERE id = ?3 AND type = ?4 AND user_id = ",
                owner!()
            ],
            &self.category_id,
            self.r#type
        )
    }

    pub fn check(&self, accounts: &[Row], category: &[Row], kept: &[&str]) -> Result<(), Failure> {
        open_accounts::check(accounts, 1, kept)?;
        if category.is_empty() {
            return Err(Failure::said(
                400,
                "Elige una categoría del mismo tipo que el movimiento.",
            ));
        }
        Ok(())
    }

    fn income(&self, id: &str) -> [Income; 1] {
        [Income {
            id: id.into(),
            account_id: self.account_id.clone(),
            amount: self.amount,
        }]
    }
}

#[derive(Serialize)]
struct Transaction {
    #[serde(flatten)]
    what: What,
    date: String,
    /// Of a purchase with a credit card. Missing in what older versions of the app send.
    #[serde(skip_serializing_if = "Option::is_none")]
    installments: Option<i64>,
}

impl Transaction {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let (what, date) = What::read(fields)?;
        Ok(Self {
            what,
            date,
            installments: match fields.maybe_whole("installments", &INSTALLMENTS)? {
                Some(None) => return Err(Failure::said(400, INSTALLMENTS.not_whole)),
                other => other.flatten(),
            },
        })
    }
}

const NAMES: [&str; 11] = [
    "id",
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "date",
    "installments",
    "accountName",
    "categoryName",
    "categoryIcon",
];

macro_rules! from {
    () => {
        concat!(
            " FROM transactions t JOIN accounts a ON a.id = t.account_id
              JOIN categories c ON c.id = t.category_id WHERE t.user_id = ",
            owner!()
        )
    };
}
macro_rules! select {
    () => {
        concat!(
            "SELECT t.id, t.type, t.amount, t.account_id, t.category_id, t.note, t.date, t.installments,
               a.name, c.name, c.icon",
            from!()
        )
    };
}
const NEWEST_FIRST: &str = " ORDER BY t.date DESC, t.created_at DESC";

pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let [first, last] = asked_month(caller)?;
    let mut query = mine!(
        caller.who,
        [select!(), " AND t.date BETWEEN ?3 AND ?4"],
        &first,
        &last
    );
    query.append(NEWEST_FIRST);
    Ok(all(&caller.run(vec![query]).await?[0], &NAMES))
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let query = mine!(caller.who, [select!(), " AND t.id = ?3"], id);
    let answers = caller.run(vec![query]).await?;
    Ok(answers[0].first().ok_or(NOT_FOUND)?.json(&NAMES))
}

/// In every month. The totals count all of them, even those past the limit.
pub async fn search<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let search = Search::read(caller.request)?;
    let columns = [
        "t.note || ' ' || c.name || ' ' || a.name",
        "t.amount",
        "t.date",
    ];
    let narrow = |mut statement: Statement| {
        search.narrow(&mut statement, columns);
        match search.kind {
            Some("transfer") => statement.append(" AND 0"),
            Some("income") => statement.append(" AND t.type = 'income'"),
            Some(_) => statement.append(" AND t.type = 'expense'"),
            None => {}
        }
        statement
    };
    let mut found = narrow(mine!(caller.who, [select!()]));
    found.append(NEWEST_FIRST);
    found.append(&format!(" LIMIT {MAX_FOUND}"));
    let mut totals = narrow(mine!(
        caller.who,
        ["SELECT t.type, count(*), sum(t.amount)", from!()]
    ));
    totals.append(" GROUP BY t.type");
    let mut statements = vec![found, totals];
    if matches!(search.kind, None | Some("transfer")) {
        statements.push(transfers::search(&caller.who, &search, MAX_FOUND));
    }
    let answers = caller.run(statements).await?;
    let (mut count, mut income, mut expense) = (0, 0, 0);
    for row in &answers[1] {
        count += row.integer(1)?;
        match row.text(0)? {
            "income" => income = row.integer(2)?,
            _ => expense = row.integer(2)?,
        }
    }
    Ok(json!({
        "transactions": all(&answers[0], &NAMES), "count": count, "income": income, "expense": expense,
        "transfers": answers.get(2).map_or_else(|| json!([]), |rows| all(rows, &transfers::NAMES)),
    }))
}

const SAVED: [&str; 8] = [
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "date",
    "installments",
    "isTheirs?",
];

/// The one with that id, whoever it belongs to: the last column tells whether it is the user's.
fn select_saved(who: &Who, id: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT type, amount, account_id, category_id, note, date, installments, user_id IS ",
            owner!(),
            " FROM transactions WHERE id = ?3"
        ],
        id
    )
}

fn theirs(rows: &[Row]) -> Option<Value> {
    let row = rows.first()?.json(&SAVED);
    (row["isTheirs"] == true).then_some(row)
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Transaction::read(&fields)?;
    let what = &input.what;
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    select_saved(who, &id),
                    open_accounts::select(who, Some(&what.account_id), None),
                    what.select_category(who),
                ])
                .await?;
            if !answers[0].is_empty() {
                // The same request already created it. The id of another user's is as if it did not exist.
                return check_same(&theirs(&answers[0]).ok_or(NOT_FOUND)?, &input);
            }
            what.check(&answers[1], &answers[2], &[])?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO transactions (id, user_id, type, amount, account_id, category_id, note, date, installments)
                     VALUES (?3, ", owner!(), ", ?4, ?5, ?6, ?7, ?8, ?9, coalesce(?10, 1))"
                ],
                &id,
                what.r#type,
                what.amount,
                &what.account_id,
                &what.category_id,
                &what.note,
                &input.date,
                input.installments
            ));
            if what.r#type == "income" {
                share_out(change, &what.income(&id)).await?;
            }
            Ok(())
        })
        .await?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let input = Transaction::read(&Fields::read(caller.request)?)?;
    let what = &input.what;
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    select_saved(who, id),
                    open_accounts::select(who, Some(&what.account_id), None),
                    what.select_category(who),
                ])
                .await?;
            let current = theirs(&answers[0]).ok_or(NOT_FOUND)?;
            let account_id = current["accountId"].as_str().unwrap_or_default();
            what.check(&answers[1], &answers[2], &[account_id])?;
            change.write(mine!(
                who,
                [
                    "UPDATE transactions SET type = ?4, amount = ?5, account_id = ?6, category_id = ?7, note = ?8,
                       date = ?9, installments = coalesce(?10, installments)
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                what.r#type,
                what.amount,
                &what.account_id,
                &what.category_id,
                &what.note,
                &input.date,
                input.installments
            ));
            let was_expense = current["type"] == "expense";
            let money_is_the_same = current["type"] == what.r#type
                && current["amount"] == what.amount
                && account_id == what.account_id;
            if money_is_the_same {
                return Ok(());
            }
            // Incomes that were never shared out stay that way when they are corrected. An expense
            // was not an income until now, so it is shared out like a new one.
            let was_shared = take_back(change, id).await?;
            if what.r#type == "income" && (was_shared || was_expense) {
                share_out(change, &what.income(id)).await?;
            }
            Ok(())
        })
        .await?;
    saved(id)
}

pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    caller
        .change(async |change| {
            let delete = mine!(
                change.who,
                [
                    "DELETE FROM transactions WHERE id = ?3 AND user_id = ",
                    owner!(),
                    " RETURNING id"
                ],
                id
            );
            if change.read(vec![delete]).await?[0].is_empty() {
                return Err(NOT_FOUND);
            }
            take_back(change, id).await
        })
        .await?;
    done()
}
