//! The pockets that ask for a part of each income.

use std::collections::HashMap;

use super::balances::{account_balance, account_reserved, pocket_balance};
use crate::caller::Change;
use crate::db::Database;
use crate::http::Failure;
use crate::rules::{bogota_day, percent::share_of};
use crate::{mine, owner};

pub struct Income {
    pub id: String,
    pub account_id: String,
    pub amount: i64,
}

struct Pocket {
    id: String,
    missing: Option<i64>,
    percent: f64,
}

#[derive(Default)]
struct Account {
    available: i64,
    pockets: Vec<Pocket>,
}

/// Sends each active pocket its share of the incomes of its account, which were already written.
/// Never goes over the goal of a pocket or the money there was when each income came. Shares are
/// rounded down to whole pesos.
pub async fn share_out<D: Database>(
    change: &mut Change<'_, D>,
    incomes: &[Income],
) -> Result<(), Failure> {
    let who = change.who;
    let accounts = serde_json::json!(
        incomes
            .iter()
            .map(|one| &one.account_id)
            .collect::<Vec<_>>()
    );
    let ids = serde_json::json!(incomes.iter().map(|one| &one.id).collect::<Vec<_>>());
    let answers = change
        .read(vec![
            mine!(
                who,
                [
                    "SELECT id, ", account_balance!(), " - ", account_reserved!(),
                    " FROM accounts WHERE id IN (SELECT value FROM json_each(?3)) AND user_id = ", owner!()
                ],
                &accounts.to_string()
            ),
            mine!(
                who,
                [
                    "SELECT id, account_id, goal_amount - ", pocket_balance!(), ", income_percent
                     FROM pockets WHERE account_id IN (SELECT value FROM json_each(?3)) AND user_id = ", owner!(),
                    " AND status = 'active' AND income_percent > 0 ORDER BY created_at, id"
                ],
                &accounts.to_string()
            ),
            mine!(
                who,
                [
                    "SELECT source_transaction_id, count(*) FROM pocket_movements
                     WHERE source_transaction_id IN (SELECT value FROM json_each(?3)) AND user_id = ", owner!(),
                    " GROUP BY source_transaction_id"
                ],
                &ids.to_string()
            ),
        ])
        .await?;
    let mut accounts: HashMap<&str, Account> = HashMap::new();
    for row in &answers[0] {
        accounts.entry(row.text(0)?).or_default().available = row.integer(1)?;
    }
    for row in &answers[1] {
        accounts
            .entry(row.text(1)?)
            .or_default()
            .pockets
            .push(Pocket {
                id: row.text(0)?.into(),
                missing: row.maybe_integer(2)?,
                percent: row.real(3)?,
            });
    }
    // They make the ids unique when an income had already been shared out.
    let mut revisions = HashMap::new();
    for row in &answers[2] {
        revisions.insert(row.text(0)?, row.integer(1)?);
    }
    // An income cannot fill a pocket with the money of the ones that came after it.
    for income in incomes {
        if let Some(account) = accounts.get_mut(income.account_id.as_str()) {
            account.available -= income.amount;
        }
    }
    let mut shares = vec![];
    for income in incomes {
        let Some(account) = accounts.get_mut(income.account_id.as_str()) else {
            continue;
        };
        account.available += income.amount;
        let revision = revisions.get(income.id.as_str()).unwrap_or(&0);
        for pocket in &mut account.pockets {
            let share = share_of(income.amount, pocket.percent);
            let amount = share
                .min(pocket.missing.unwrap_or(share))
                .min(account.available);
            if amount <= 0 {
                continue;
            }
            account.available -= amount;
            pocket.missing = pocket.missing.map(|missing| missing - amount);
            let id = format!("income:{}:{}:{revision}", income.id, pocket.id);
            shares.push((id, amount, pocket.id.clone(), &income.id));
        }
    }
    if !shares.is_empty() {
        change.write(mine!(
            who,
            [
                "INSERT INTO pocket_movements (id, user_id, type, origin, amount, to_pocket_id, source_transaction_id, date)
                 SELECT json_extract(value, '$[0]'), ", owner!(), ", 'deposit', 'income', json_extract(value, '$[1]'),
                   json_extract(value, '$[2]'), json_extract(value, '$[3]'), ?4
                 FROM json_each(?3)"
            ],
            &serde_json::json!(shares).to_string(),
            &bogota_day(who.now, 0)
        ));
    }
    Ok(())
}

/// Takes back what an income put in pockets, because it was edited or deleted. If a pocket no longer
/// has the money, takes what is left. Returns whether the income was ever shared out.
pub async fn take_back<D: Database>(
    change: &mut Change<'_, D>,
    income_id: &str,
) -> Result<bool, Failure> {
    let who = change.who;
    let answers = change
        .read(vec![
            mine!(
                who,
                ["SELECT count(*) FROM pocket_movements WHERE source_transaction_id = ?3 AND user_id = ", owner!()],
                income_id
            ),
            mine!(
                who,
                [
                    "SELECT pockets.id, ", pocket_balance!(),
                    ", SUM(CASE WHEN given.to_pocket_id = pockets.id THEN given.amount ELSE -given.amount END)
                     FROM pocket_movements given
                     JOIN pockets ON pockets.id IN (given.to_pocket_id, given.from_pocket_id)
                     WHERE given.source_transaction_id = ?3 AND given.user_id = ", owner!(), " GROUP BY pockets.id"
                ],
                income_id
            ),
        ])
        .await?;
    let count = answers[0][0].integer(0)?;
    for pocket in &answers[1] {
        let id = pocket.text(0)?;
        let amount = pocket.integer(1)?.min(pocket.integer(2)?);
        if amount <= 0 {
            continue;
        }
        change.write(mine!(
            who,
            [
                "INSERT INTO pocket_movements (id, user_id, type, origin, amount, from_pocket_id, source_transaction_id, date)
                 VALUES (?3, ", owner!(), ", 'withdrawal', 'reversal', ?4, ?5, ?6, ?7)"
            ],
            &format!("reversal:{income_id}:{id}:{count}"),
            amount,
            id,
            income_id,
            &bogota_day(who.now, 0)
        ));
    }
    Ok(count > 0)
}
