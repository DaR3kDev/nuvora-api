//! The monthly contributions of the pockets.

use std::collections::{HashMap, HashSet};

use serde_json::json;

use super::balances::{account_balance, account_reserved, pocket_balance};
use crate::caller::{Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::http::Failure;
use crate::rules::bogota_day;
use crate::rules::repeat::monthly_days;
use crate::{mine, owner};

/// The pockets that have one, those already made, and what each account has available.
pub fn select(who: &Who) -> [Statement; 3] {
    [
        mine!(
            who,
            [
                "SELECT id, account_id, goal_amount - ",
                pocket_balance!(),
                ", auto_amount, auto_day, auto_since
                 FROM pockets WHERE user_id = ",
                owner!(),
                " AND status = 'active' AND auto_amount IS NOT NULL ORDER BY created_at, id"
            ]
        ),
        // None is made before its day, so the ones before `auto_since` do not matter.
        mine!(
            who,
            [
                "SELECT m.id FROM pocket_movements m JOIN pockets p ON p.id = m.to_pocket_id
                 WHERE p.user_id = ",
                owner!(),
                " AND p.status = 'active' AND m.origin = 'schedule' AND m.date >= p.auto_since"
            ]
        ),
        mine!(
            who,
            [
                "SELECT id, ",
                account_balance!(),
                " - ",
                account_reserved!(),
                " FROM accounts WHERE user_id = ",
                owner!(),
                " AND id IN (SELECT account_id FROM pockets WHERE user_id = ",
                owner!(),
                " AND status = 'active' AND auto_amount IS NOT NULL)"
            ]
        ),
    ]
}

#[derive(Default)]
struct Due {
    /// Id, amount and pocket.
    deposits: Vec<(String, i64, String)>,
    /// The pockets that met their goal.
    complete: Vec<String>,
}

fn due(answers: &[Vec<Row>], today: &str) -> Result<Due, Failure> {
    let mut made = HashSet::new();
    for row in &answers[1] {
        made.insert(row.text(0)?);
    }
    let mut available = HashMap::new();
    for row in &answers[2] {
        available.insert(row.text(0)?, row.integer(1)?);
    }
    let mut due = Due::default();
    for pocket in &answers[0] {
        let (id, mut missing) = (pocket.text(0)?, pocket.maybe_integer(2)?);
        let each = pocket.integer(3)?;
        let available = available.entry(pocket.text(1)?).or_default();
        for day in monthly_days(pocket.integer(4)?, pocket.text(5)?, today) {
            // Each pocket makes one a month at most.
            let movement = format!("schedule:{id}:{}", &day[..7]);
            if made.contains(movement.as_str()) {
                continue;
            }
            if missing.is_some_and(|missing| missing <= 0) {
                due.complete.push(id.into());
                break;
            }
            let amount = missing.unwrap_or(each).min(each);
            // One that the account cannot cover is tried again the next time.
            if amount > *available {
                continue;
            }
            *available -= amount;
            missing = missing.map(|missing| missing - amount);
            due.deposits.push((movement, amount, id.into()));
        }
    }
    Ok(due)
}

/// Whether there is something to write, with the answers to `select`.
pub fn are_due(answers: &[Vec<Row>], now: i64) -> Result<bool, Failure> {
    let due = due(answers, &bogota_day(now, 0))?;
    Ok(!due.deposits.is_empty() || !due.complete.is_empty())
}

/// Safe to call at any time: the id of each one comes from its pocket and month. Returns how many
/// it made.
pub async fn make<D: Database>(caller: &Caller<'_, D>) -> Result<usize, Failure> {
    caller
        .change(async |change| {
            let who = change.who;
            let today = bogota_day(who.now, 0);
            // Read again: another phone could have made them in between.
            let answers = change.read(select(who).into()).await?;
            let Due { deposits, complete } = due(&answers, &today)?;
            if !complete.is_empty() {
                // With the goal met there is nothing to owe. Otherwise, taking the money out later
                // would set it aside again for every month that went by.
                change.write(mine!(
                    who,
                    [
                        "UPDATE pockets SET auto_since = ?4 WHERE user_id = ", owner!(),
                        " AND id IN (SELECT value FROM json_each(?3))"
                    ],
                    &json!(complete).to_string(),
                    &bogota_day(who.now, 1)
                ));
            }
            if !deposits.is_empty() {
                change.write(mine!(
                    who,
                    [
                        "INSERT INTO pocket_movements (id, user_id, type, origin, amount, to_pocket_id, date)
                         SELECT json_extract(value, '$[0]'), ", owner!(), ", 'deposit', 'schedule',
                           json_extract(value, '$[1]'), json_extract(value, '$[2]'), ?4 FROM json_each(?3)"
                    ],
                    &json!(deposits).to_string(),
                    &today
                ));
            }
            Ok(deposits.len())
        })
        .await
}
