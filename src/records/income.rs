//! The pockets that ask for a part of each income.

use super::balances::{account_balance, account_reserved, pocket_balance};
use crate::caller::Change;
use crate::db::Database;
use crate::http::Failure;
use crate::rules::{bogota_day, percent::share_of};
use crate::{mine, owner};

pub struct Income<'a> {
    pub id: &'a str,
    pub account_id: &'a str,
    pub amount: i64,
}

/// Sends each active pocket of the account its share of an income that was already written. Never
/// goes over the goal of the pocket or the money available. Shares are rounded down to whole pesos.
pub async fn share_out<D: Database>(
    change: &mut Change<'_, D>,
    income: &Income<'_>,
) -> Result<(), Failure> {
    let who = change.who;
    let answers = change
        .read(vec![
            mine!(
                who,
                [
                    "SELECT id, goal_amount, income_percent, ",
                    pocket_balance!(),
                    " FROM pockets WHERE account_id = ?3 AND user_id = ",
                    owner!(),
                    " AND status = 'active' AND income_percent > 0 ORDER BY created_at, id"
                ],
                income.account_id
            ),
            mine!(
                who,
                [
                    "SELECT ",
                    account_balance!(),
                    " - ",
                    account_reserved!(),
                    " FROM accounts WHERE id = ?3 AND user_id = ",
                    owner!()
                ],
                income.account_id
            ),
            count_movements(change, income.id),
        ])
        .await?;
    let mut available = match answers[1].first() {
        Some(row) => row.integer(0)?,
        None => 0,
    };
    // Makes the ids unique when the income had already been shared out.
    let revision = answers[2][0].integer(0)?;
    for pocket in &answers[0] {
        let id = pocket.text(0)?;
        let share = share_of(income.amount, pocket.real(2)?);
        let missing = match pocket.maybe_integer(1)? {
            Some(goal) => goal - pocket.integer(3)?,
            None => share,
        };
        let amount = share.min(missing).min(available);
        if amount <= 0 {
            continue;
        }
        available -= amount;
        change.write(mine!(
            who,
            [
                "INSERT INTO pocket_movements (id, user_id, type, origin, amount, to_pocket_id, source_transaction_id, date)
                 VALUES (?3, ", owner!(), ", 'deposit', 'income', ?4, ?5, ?6, ?7)"
            ],
            &format!("income:{}:{id}:{revision}", income.id),
            amount,
            id,
            income.id,
            &bogota_day(who.now, 0)
        ));
    }
    Ok(())
}

fn count_movements<D: Database>(change: &Change<'_, D>, income_id: &str) -> crate::db::Statement {
    mine!(
        change.who,
        [
            "SELECT count(*) FROM pocket_movements WHERE source_transaction_id = ?3 AND user_id = ",
            owner!()
        ],
        income_id
    )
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
            count_movements(change, income_id),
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
