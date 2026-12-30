//! Movements that repeat. Nobody records them: the app asks for it when it opens.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::json;

use super::income::{Income, share_out};
use super::transactions::What;
use super::{all, contributions, done, open_accounts, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, check_same};
use crate::http::Failure;
use crate::rules::bogota_day;
use crate::rules::repeat::{FREQUENCIES, next_date};
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Ese movimiento ya no existe.");

#[derive(Serialize)]
struct Recurring {
    #[serde(flatten)]
    what: What,
    /// The next one to record. It is not compared: it may have moved on already.
    #[serde(skip)]
    date: String,
    frequency: &'static str,
    /// Paused ones record nothing, and do not catch up later.
    active: bool,
}

impl Recurring {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let (what, date) = What::read(fields)?;
        Ok(Self {
            what,
            date,
            frequency: fields.one_of("frequency", &FREQUENCIES, "Elige cada cuánto se repite.")?,
            active: fields.yes_or_no("active")?,
        })
    }

    /// A date in the past would fill months that the user may have recorded by hand.
    fn check_future(&self, now: i64) -> Result<(), Failure> {
        // The phone can be some hours behind Colombia.
        if self.date < bogota_day(now, -1) {
            return Err(Failure::said(400, "Elige una fecha desde hoy en adelante."));
        }
        Ok(())
    }
}

const NAMES: [&str; 13] = [
    "id",
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "date",
    "frequency",
    "startDate",
    "active?",
    "accountName",
    "categoryName",
    "categoryIcon",
];

macro_rules! select {
    () => {
        concat!(
            "SELECT r.id, r.type, r.amount, r.account_id, r.category_id, r.note, r.next_date, r.frequency,
               r.start_date, r.active, a.name, c.name, c.icon
             FROM recurring_transactions r JOIN accounts a ON a.id = r.account_id
             JOIN categories c ON c.id = r.category_id WHERE r.user_id = ",
            owner!()
        )
    };
}

pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let query = mine!(caller.who, [select!(), " ORDER BY r.next_date, r.id"]);
    Ok(all(&caller.run(vec![query]).await?[0], &NAMES))
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let query = mine!(caller.who, [select!(), " AND r.id = ?3"], id);
    let answers = caller.run(vec![query]).await?;
    Ok(answers[0].first().ok_or(NOT_FOUND)?.json(&NAMES))
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Recurring::read(&fields)?;
    let what = &input.what;
    caller
        .change(async |change| {
            let who = change.who;
            let select_saved = mine!(
                who,
                [
                    "SELECT type, amount, account_id, category_id, note, frequency, active, user_id = ", owner!(),
                    " FROM recurring_transactions WHERE id = ?3"
                ],
                &id
            );
            let answers = change
                .read(vec![
                    select_saved,
                    open_accounts::select(who, Some(&what.account_id), None),
                    what.select_category(who),
                ])
                .await?;
            if let Some(row) = answers[0].first() {
                let existing = row.json(&[
                    "type", "amount", "accountId", "categoryId", "note", "frequency", "active?", "isTheirs?",
                ]);
                if existing["isTheirs"] == false {
                    return Err(NOT_FOUND);
                }
                return check_same(&existing, &input);
            }
            input.check_future(who.now)?;
            what.check(&answers[1], &answers[2], &[])?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO recurring_transactions
                       (id, user_id, type, amount, account_id, category_id, note, frequency, active, start_date, next_date)
                     VALUES (?3, ", owner!(), ", ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)"
                ],
                &id,
                what.r#type,
                what.amount,
                &what.account_id,
                &what.category_id,
                &what.note,
                input.frequency,
                i64::from(input.active),
                &input.date
            ));
            Ok(())
        })
        .await?;
    record_due(caller).await?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let input = Recurring::read(&Fields::read(caller.request)?)?;
    let what = &input.what;
    caller
        .change(async |change| {
            let who = change.who;
            let select_current = mine!(
                who,
                [
                    "SELECT account_id, frequency, active, start_date, next_date FROM recurring_transactions
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id
            );
            let answers = change
                .read(vec![
                    select_current,
                    open_accounts::select(who, Some(&what.account_id), None),
                    what.select_category(who),
                ])
                .await?;
            let current = answers[0].first().ok_or(NOT_FOUND)?;
            // In an archived account it can only stay paused.
            let kept = (!input.active).then_some(current.text(0)?);
            what.check(&answers[1], &answers[2], kept.as_slice())?;
            let (mut start, mut next) = (current.text(3)?, current.text(4)?.to_owned());
            if input.date != next {
                input.check_future(who.now)?;
                start = &input.date;
                next.clone_from(&input.date);
            } else if input.frequency != current.text(1)? {
                start = &input.date;
            }
            // What was due while it was paused is not recorded.
            if current.integer(2)? == 0 && next < bogota_day(who.now, 0) {
                next = next_date(start, input.frequency, &bogota_day(who.now, -1)).unwrap_or(next);
            }
            change.write(mine!(
                who,
                [
                    "UPDATE recurring_transactions SET type = ?4, amount = ?5, account_id = ?6, category_id = ?7,
                       note = ?8, frequency = ?9, active = ?10, start_date = ?11, next_date = ?12
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                what.r#type,
                what.amount,
                &what.account_id,
                &what.category_id,
                &what.note,
                input.frequency,
                i64::from(input.active),
                start,
                &next
            ));
            Ok(())
        })
        .await?;
    record_due(caller).await?;
    saved(id)
}

/// What it already recorded stays.
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let delete = mine!(
        caller.who,
        [
            "DELETE FROM recurring_transactions WHERE id = ?3 AND user_id = ",
            owner!(),
            " RETURNING id"
        ],
        id
    );
    if caller.run(vec![delete]).await?[0].is_empty() {
        return Err(NOT_FOUND);
    }
    done()
}

/// What has a date and nobody records. Most of the times there is nothing to do, nor to lock.
pub async fn run<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let who = &caller.who;
    let mut statements = contributions::select(who).to_vec();
    statements.push(select_due(who));
    let answers = caller.run(statements).await?;
    let mut made = 0;
    if !answers[3].is_empty() {
        // First the incomes: the contributions may need that money.
        made += record(caller).await?;
    }
    if made > 0 || contributions::are_due(&answers, who.now)? {
        made += contributions::make(caller).await?;
    }
    Ok(json!({ "made": made }))
}

/// By date, and the incomes of each one at the end: see `record`.
fn select_due(who: &Who) -> Statement {
    mine!(
        who,
        [
            "SELECT id, type, amount, account_id, frequency, start_date, next_date
             FROM recurring_transactions
             WHERE user_id = ",
            owner!(),
            " AND active = 1 AND next_date <= ?3 ORDER BY next_date, id"
        ],
        &bogota_day(who.now, 0)
    )
}

async fn record_due<D: Database>(caller: &Caller<'_, D>) -> Result<(), Failure> {
    let due = caller.run(vec![select_due(&caller.who)]).await?;
    if !due[0].is_empty() {
        record(caller).await?;
    }
    Ok(())
}

/// Safe to call at any time: the id of each movement comes from its rule and date, and the rule
/// moves on at the same time, so one the user deletes does not come back. Everything goes in a few
/// trips, even after a year away. Returns how many there were.
async fn record<D: Database>(caller: &Caller<'_, D>) -> Result<usize, Failure> {
    let today = bogota_day(caller.who.now, 0);
    caller
        .change(async |change| {
            let who = change.who;
            // Read again: another phone could have recorded them in between.
            let rules = change.read(vec![select_due(who)]).await?.remove(0);
            let (mut dates, mut moves, mut incomes) = (vec![], vec![], vec![]);
            for rule in &rules {
                let (id, mut date) = (rule.text(0)?, rule.text(6)?.to_owned());
                while date <= today {
                    if rule.text(1)? == "income" {
                        incomes.push(Income {
                            id: format!("{id}_{date}"),
                            account_id: rule.text(3)?.into(),
                            amount: rule.integer(2)?,
                        });
                    }
                    let next = next_date(rule.text(5)?, rule.text(4)?, &date)
                        .ok_or_else(|| Failure::Broken(format!("No date after {date}")))?;
                    dates.push((id, std::mem::replace(&mut date, next)));
                }
                moves.push((id, date));
            }
            if dates.is_empty() {
                return Ok(0);
            }
            change.write(mine!(
                who,
                [
                    "UPDATE recurring_transactions SET next_date = (
                       SELECT json_extract(value, '$[1]') FROM json_each(?3)
                       WHERE json_extract(value, '$[0]') = recurring_transactions.id
                     ) WHERE user_id = ", owner!(),
                    " AND id IN (SELECT json_extract(value, '$[0]') FROM json_each(?3))"
                ],
                &json!(moves).to_string()
            ));
            let insert = mine!(
                who,
                [
                    "INSERT INTO transactions (id, user_id, type, amount, account_id, category_id, note, date)
                     SELECT r.id || '_' || json_extract(one.value, '$[1]'), r.user_id, r.type, r.amount, r.account_id,
                       r.category_id, r.note, json_extract(one.value, '$[1]')
                     FROM json_each(?3) one JOIN recurring_transactions r ON r.id = json_extract(one.value, '$[0]')
                     WHERE r.user_id = ", owner!(), " ON CONFLICT DO NOTHING RETURNING id"
                ],
                &json!(dates).to_string()
            );
            let answers = change.read(vec![insert]).await?;
            let added: HashSet<&str> = ids(&answers[0])?;
            incomes.retain(|income| added.contains(income.id.as_str()));
            if !incomes.is_empty() {
                share_out(change, &incomes).await?;
            }
            Ok(added.len())
        })
        .await
}

fn ids(rows: &[Row]) -> Result<HashSet<&str>, Failure> {
    rows.iter().map(|row| Ok(row.text(0)?)).collect()
}
