use serde::Serialize;
use serde_json::Value;

use super::balances::{account_balance, account_reserved};
use super::search::Search;
use super::{all, asked_month, done, open_accounts, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, check_same};
use crate::http::Failure;
use crate::rules::money::format_money;
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Esa transferencia ya no existe.");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Transfer {
    amount: i64,
    from_account_id: String,
    to_account_id: String,
    date: String,
    note: String,
}

impl Transfer {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let transfer = Self {
            amount: fields.amount("amount")?,
            from_account_id: fields.chosen("fromAccountId", "Elige de qué cuenta sale.")?,
            to_account_id: fields.chosen("toAccountId", "Elige a qué cuenta llega.")?,
            date: fields.date()?,
            note: fields.note()?,
        };
        if transfer.from_account_id == transfer.to_account_id {
            return Err(Failure::said(400, "Elige dos cuentas distintas."));
        }
        Ok(transfer)
    }

    fn select_accounts(&self, who: &Who) -> Statement {
        open_accounts::select(who, Some(&self.from_account_id), Some(&self.to_account_id))
    }
}

/// One that is already saved.
struct Saved {
    amount: i64,
    from: String,
    to: String,
}

/// How much an account changes with the transfers that are added and taken away.
fn effect(account: &str, amount: i64, from: &str, to: &str) -> i64 {
    if account == to {
        amount
    } else if account == from {
        -amount
    } else {
        0
    }
}

pub const NAMES: [&str; 8] = [
    "id",
    "amount",
    "fromAccountId",
    "toAccountId",
    "note",
    "date",
    "fromName",
    "toName",
];

macro_rules! select {
    () => {
        concat!(
            "SELECT t.id, t.amount, t.from_account_id, t.to_account_id, t.note, t.date, f.name, o.name
             FROM transfers t JOIN accounts f ON f.id = t.from_account_id
             JOIN accounts o ON o.id = t.to_account_id WHERE t.user_id = ",
            owner!()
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

pub fn search(who: &Who, search: &Search, max: usize) -> Statement {
    let mut query = mine!(who, [select!()]);
    let columns = [
        "t.note || ' ' || f.name || ' ' || o.name",
        "t.amount",
        "t.date",
    ];
    search.narrow(&mut query, columns);
    query.append(NEWEST_FIRST);
    query.append(&format!(" LIMIT {max}"));
    query
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let query = mine!(caller.who, [select!(), " AND t.id = ?3"], id);
    let answers = caller.run(vec![query]).await?;
    Ok(answers[0].first().ok_or(NOT_FOUND)?.json(&NAMES))
}

const SAVED: [&str; 6] = [
    "amount",
    "fromAccountId",
    "toAccountId",
    "note",
    "date",
    "isTheirs?",
];

/// The one with that id, whoever it belongs to: the last column tells whether it is the user's.
fn select_saved(who: &Who, id: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT amount, from_account_id, to_account_id, note, date, user_id = ",
            owner!(),
            " FROM transfers WHERE id = ?3"
        ],
        id
    )
}

fn theirs(rows: &[Row]) -> Result<Saved, Failure> {
    let row = rows.first().ok_or(NOT_FOUND)?;
    if row.integer(5)? == 0 {
        return Err(NOT_FOUND);
    }
    Ok(Saved {
        amount: row.integer(0)?,
        from: row.text(1)?.into(),
        to: row.text(2)?.into(),
    })
}

/// What the accounts that can lose money have: `from`, and the one that had received it.
fn select_money(who: &Who, from: Option<&str>, id: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT id, name, ",
            account_balance!(),
            ", ",
            account_reserved!(),
            " FROM accounts WHERE user_id = ",
            owner!(),
            " AND id IN (?3, (SELECT to_account_id FROM transfers WHERE id = ?4))
             ORDER BY id = ?3 DESC"
        ],
        from,
        id
    )
}

/// Refuses to take money that a pocket of the accounts holds. An account without pockets can go
/// below zero, as with an expense: maybe an income is still to be recorded.
fn check_pockets(accounts: &[Row], change_of: impl Fn(&str) -> i64) -> Result<(), Failure> {
    for row in accounts {
        let (balance, reserved) = (row.integer(2)?, row.integer(3)?);
        let had = balance - reserved;
        let has = had + change_of(row.text(0)?);
        if has < 0 && has < had && reserved > 0 {
            let (name, had) = (row.text(1)?, format_money(had.max(0)));
            return Err(Failure::told(
                409,
                format!("{name} solo tiene {had} fuera de las cajitas."),
            ));
        }
    }
    Ok(())
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Transfer::read(&fields)?;
    let (from, to) = (&input.from_account_id, &input.to_account_id);
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    select_saved(who, &id),
                    input.select_accounts(who),
                    select_money(who, Some(from), &id),
                ])
                .await?;
            if let Some(row) = answers[0].first() {
                let saved: Value = row.json(&SAVED);
                if saved["isTheirs"] == false {
                    return Err(NOT_FOUND);
                }
                return check_same(&saved, &input);
            }
            open_accounts::check(&answers[1], 2, &[])?;
            check_pockets(&answers[2], |account| effect(account, input.amount, from, to))?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO transfers (id, user_id, amount, from_account_id, to_account_id, note, date)
                     VALUES (?3, ", owner!(), ", ?4, ?5, ?6, ?7, ?8)"
                ],
                &id,
                input.amount,
                from,
                to,
                &input.note,
                &input.date
            ));
            Ok(())
        })
        .await?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let input = Transfer::read(&Fields::read(caller.request)?)?;
    let (from, to) = (&input.from_account_id, &input.to_account_id);
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    select_saved(who, id),
                    input.select_accounts(who),
                    select_money(who, Some(from), id),
                ])
                .await?;
            let old = theirs(&answers[0])?;
            open_accounts::check(&answers[1], 2, &[&old.from, &old.to])?;
            check_pockets(&answers[2], |account| {
                effect(account, input.amount, from, to)
                    - effect(account, old.amount, &old.from, &old.to)
            })?;
            change.write(mine!(
                who,
                [
                    "UPDATE transfers SET amount = ?4, from_account_id = ?5, to_account_id = ?6, note = ?7, date = ?8
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                input.amount,
                from,
                to,
                &input.note,
                &input.date
            ));
            Ok(())
        })
        .await?;
    saved(id)
}

pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    caller
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![select_saved(who, id), select_money(who, None, id)])
                .await?;
            let old = theirs(&answers[0])?;
            check_pockets(&answers[1], |account| {
                -effect(account, old.amount, &old.from, &old.to)
            })?;
            change.write(mine!(
                who,
                [
                    "DELETE FROM transfers WHERE id = ?3 AND user_id = ",
                    owner!()
                ],
                id
            ));
            Ok(())
        })
        .await?;
    done()
}
