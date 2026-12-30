use std::collections::HashMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::{done, open_accounts, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, check_same};
use crate::http::Failure;
use crate::rules::money::format_money;
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Esa deuda ya no existe.");
const NO_PAYMENT: Failure = Failure::said(404, "Ese abono ya no existe.");

const MISSING_DAY: &str = "Escribe la fecha.";
const WRONG_DAY: &str = "Escribe la fecha como AAAA-MM-DD.";

/// `None` when the money did not go through any account, or it was before using Nuvora.
fn read_account(fields: &Fields) -> Result<Option<String>, Failure> {
    fields.chosen_or_none("accountId", "Elige una cuenta.")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Debt {
    /// `owe` is money the user has to give back. `lent` is money they are owed.
    kind: &'static str,
    person: String,
    amount: i64,
    account_id: Option<String>,
    date: String,
    due_date: Option<String>,
    note: String,
}

impl Debt {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let debt = Self {
            kind: fields.one_of("kind", &["owe", "lent"], "Elige si debes o te deben.")?,
            person: fields.name("person", "Escribe con quién es la deuda.", 40)?,
            amount: fields.amount("amount")?,
            account_id: read_account(fields)?,
            date: fields.day("date", MISSING_DAY, WRONG_DAY)?,
            due_date: fields.day_or_none("dueDate", MISSING_DAY, WRONG_DAY)?,
            note: fields.note()?,
        };
        if debt.due_date.as_ref().is_some_and(|due| *due < debt.date) {
            return Err(Failure::said(
                400,
                "La fecha para pagar no puede ser antes de la deuda.",
            ));
        }
        Ok(debt)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payment {
    amount: i64,
    account_id: Option<String>,
    date: String,
}

impl Payment {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        Ok(Self {
            amount: fields.amount("amount")?,
            account_id: read_account(fields)?,
            date: fields.day("date", MISSING_DAY, WRONG_DAY)?,
        })
    }
}

fn check_account(
    rows: &[Row],
    account: Option<&String>,
    kept: Option<&str>,
) -> Result<(), Failure> {
    let count = usize::from(account.is_some());
    open_accounts::check(rows, count, kept.as_slice())
}

/// A debt cannot have more paid than what it was.
fn check_paid(amount: i64, paid: i64) -> Result<(), Failure> {
    if paid <= amount {
        return Ok(());
    }
    let (amount, paid) = (format_money(amount), format_money(paid));
    Err(Failure::told(
        409,
        format!("Los abonos sumarían {paid}, más que la deuda de {amount}."),
    ))
}

/// From the newest, and the payments of each one too.
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let who = &caller.who;
    let answers =
        caller
            .run(vec![
                mine!(
                who,
                [
                    "SELECT id, kind, person, amount, account_id, note, date, due_date FROM debts
                     WHERE user_id = ", owner!(), " ORDER BY date DESC, created_at DESC"
                ]
            ),
                mine!(
                    who,
                    [
                        "SELECT id, amount, account_id, date, debt_id FROM debt_payments
                     WHERE user_id = ",
                        owner!(),
                        " ORDER BY date DESC, created_at DESC"
                    ]
                ),
            ])
            .await?;
    let mut payments: HashMap<&str, (i64, Vec<Value>)> = HashMap::new();
    for row in &answers[1] {
        let (paid, own) = payments.entry(row.text(4)?).or_default();
        *paid += row.integer(1)?;
        own.push(row.json(&["id", "amount", "accountId", "date"]));
    }
    let debts = answers[0].iter().map(|row| {
        let mut debt = row.json(&[
            "id",
            "kind",
            "person",
            "amount",
            "accountId",
            "note",
            "date",
            "dueDate",
        ]);
        let (paid, own) = payments.remove(row.text(0)?).unwrap_or_default();
        debt["paid"] = paid.into();
        debt["payments"] = own.into();
        Ok(debt)
    });
    debts.collect::<Result<Value, Failure>>()
}

/// The one of the user, with what has been paid of it.
fn select_one(who: &Who, id: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT amount, account_id, COALESCE((SELECT SUM(amount) FROM debt_payments WHERE debt_id = debts.id), 0)
             FROM debts WHERE id = ?3 AND user_id = ", owner!()
        ],
        id
    )
}

fn select_account(who: &Who, account: Option<&String>) -> Statement {
    open_accounts::select(who, account.map(String::as_str), None)
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Debt::read(&fields)?;
    let account = input.account_id.as_ref();
    caller
        .change(async |change| {
            let who = change.who;
            let select_saved = mine!(
                who,
                [
                    "SELECT kind, person, amount, account_id, date, due_date, note, user_id = ", owner!(),
                    " FROM debts WHERE id = ?3"
                ],
                &id
            );
            let answers = change
                .read(vec![select_saved, select_account(who, account)])
                .await?;
            if let Some(row) = answers[0].first() {
                let existing = row.json(&[
                    "kind", "person", "amount", "accountId", "date", "dueDate", "note", "isTheirs?",
                ]);
                if existing["isTheirs"] == false {
                    return Err(NOT_FOUND);
                }
                return check_same(&existing, &input);
            }
            check_account(&answers[1], account, None)?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO debts (id, user_id, kind, person, amount, account_id, date, due_date, note)
                     VALUES (?3, ", owner!(), ", ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
                ],
                &id,
                input.kind,
                &input.person,
                input.amount,
                account,
                &input.date,
                input.due_date.as_ref(),
                &input.note
            ));
            Ok(())
        })
        .await?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let input = Debt::read(&Fields::read(caller.request)?)?;
    let account = input.account_id.as_ref();
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![select_one(who, id), select_account(who, account)])
                .await?;
            let current = answers[0].first().ok_or(NOT_FOUND)?;
            check_account(&answers[1], account, current.maybe_text(1)?)?;
            check_paid(input.amount, current.integer(2)?)?;
            change.write(mine!(
                who,
                [
                    "UPDATE debts SET kind = ?4, person = ?5, amount = ?6, account_id = ?7, date = ?8, due_date = ?9,
                       note = ?10 WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                input.kind,
                &input.person,
                input.amount,
                account,
                &input.date,
                input.due_date.as_ref(),
                &input.note
            ));
            Ok(())
        })
        .await?;
    saved(id)
}

/// With its payments: the accounts go back to how they were without it.
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let who = &caller.who;
    let answers = caller
        .run(vec![
            mine!(
                who,
                [
                    "DELETE FROM debt_payments WHERE debt_id = ?3 AND user_id = ",
                    owner!()
                ],
                id
            ),
            mine!(
                who,
                [
                    "DELETE FROM debts WHERE id = ?3 AND user_id = ",
                    owner!(),
                    " RETURNING id"
                ],
                id
            ),
        ])
        .await?;
    if answers[1].is_empty() {
        return Err(NOT_FOUND);
    }
    done()
}

pub async fn add_payment<D: Database>(caller: &Caller<'_, D>, debt_id: &str) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Payment::read(&fields)?;
    let account = input.account_id.as_ref();
    caller
        .change(async |change| {
            let who = change.who;
            let select_saved = mine!(
                who,
                [
                    "SELECT amount, account_id, date, debt_id, user_id = ",
                    owner!(),
                    " FROM debt_payments WHERE id = ?3"
                ],
                &id
            );
            let answers = change
                .read(vec![
                    select_one(who, debt_id),
                    select_saved,
                    select_account(who, account),
                ])
                .await?;
            let debt = answers[0].first().ok_or(NOT_FOUND)?;
            if let Some(row) = answers[1].first() {
                let existing = row.json(&["amount", "accountId", "date", "debtId", "isTheirs?"]);
                if existing["isTheirs"] == false {
                    return Err(NO_PAYMENT);
                }
                check_same(&existing, &json!({ "debtId": debt_id }))?;
                return check_same(&existing, &input);
            }
            check_account(&answers[2], account, None)?;
            check_paid(debt.integer(0)?, debt.integer(2)? + input.amount)?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO debt_payments (id, user_id, debt_id, amount, account_id, date)
                     VALUES (?3, ",
                    owner!(),
                    ", ?4, ?5, ?6, ?7)"
                ],
                &id,
                debt_id,
                input.amount,
                account,
                &input.date
            ));
            Ok(())
        })
        .await?;
    saved(&id)
}

pub async fn update_payment<D: Database>(
    caller: &Caller<'_, D>,
    debt_id: &str,
    id: &str,
) -> Answer {
    let input = Payment::read(&Fields::read(caller.request)?)?;
    let account = input.account_id.as_ref();
    caller
        .change(async |change| {
            let who = change.who;
            let select_current = mine!(
                who,
                [
                    "SELECT amount, account_id FROM debt_payments WHERE id = ?3 AND debt_id = ?4 AND user_id = ",
                    owner!()
                ],
                id,
                debt_id
            );
            let answers = change
                .read(vec![
                    select_current,
                    select_one(who, debt_id),
                    select_account(who, account),
                ])
                .await?;
            let current = answers[0].first().ok_or(NO_PAYMENT)?;
            let debt = answers[1].first().ok_or(NOT_FOUND)?;
            check_account(&answers[2], account, current.maybe_text(1)?)?;
            let others = debt.integer(2)? - current.integer(0)?;
            check_paid(debt.integer(0)?, others + input.amount)?;
            change.write(mine!(
                who,
                [
                    "UPDATE debt_payments SET amount = ?4, account_id = ?5, date = ?6
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                input.amount,
                account,
                &input.date
            ));
            Ok(())
        })
        .await?;
    saved(id)
}

pub async fn remove_payment<D: Database>(
    caller: &Caller<'_, D>,
    debt_id: &str,
    id: &str,
) -> Answer {
    let delete = mine!(
        caller.who,
        [
            "DELETE FROM debt_payments WHERE id = ?3 AND debt_id = ?4 AND user_id = ",
            owner!(),
            " RETURNING id"
        ],
        id,
        debt_id
    );
    if caller.run(vec![delete]).await?[0].is_empty() {
        return Err(NO_PAYMENT);
    }
    done()
}
