use sea_orm::sea_query::{Expr, ExprTrait, Func};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};
use serde_json::json;

use super::domain::{Asking, Deposit, Given, Income, Scheduled, Share};
use crate::infrastructure::database::entities::accounts;
use crate::infrastructure::database::entities::pocket_movements::{
    Column as Moved, Entity as Movements, Relation,
};
use crate::infrastructure::database::entities::pockets::{Column, Entity};
use crate::infrastructure::database::query::{ask, build, insert, insert_from, item, list, same};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::modules::accounts::balances::{
    account_balance, account_reserved, pocket_balance, signed,
};
use crate::shared::utils::bogota_day;

/// What each account has out of its pockets.
fn available(who: &Who) -> Select<accounts::Entity> {
    accounts::Entity::find()
        .select_only()
        .column(accounts::Column::Id)
        .expr(account_balance().sub(account_reserved()))
        .filter(mine(who, accounts::Column::UserId))
}

/// What each pocket needs to meet its goal, or nothing without one.
fn missing() -> Expr {
    Column::GoalAmount.into_expr().sub(pocket_balance())
}

/// Since the first day of that month: with another day of the month, the one already made in it still
/// counts.
fn is_since_that_month() -> Expr {
    let month = Func::cust("substr").args([Column::AutoSince.into_expr(), 1.into(), 7.into()]);
    Moved::Date.into_expr().gte(month)
}

/// The pockets that have one, those already made, and what each account has available.
pub fn select_scheduled(who: &Who) -> [Statement; 3] {
    let scheduled = || {
        Entity::find()
            .select_only()
            .filter(mine(who, Column::UserId))
            .filter(Column::Status.eq("active"))
            .filter(Column::AutoAmount.is_not_null())
    };
    let their_accounts = scheduled().column(Column::AccountId).into_query();
    [
        ask(scheduled()
            .columns([Column::Id, Column::AccountId])
            .expr(missing())
            .columns([Column::AutoAmount, Column::AutoDay, Column::AutoSince])
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)),
        // None is made before its day, so the ones of the months before do not matter.
        ask(Movements::find()
            .select_only()
            .column(Moved::Id)
            .join(JoinType::InnerJoin, Relation::To.def())
            .filter(mine(who, Column::UserId))
            .filter(Column::Status.eq("active"))
            .filter(Moved::Origin.eq("schedule"))
            .filter(is_since_that_month())),
        ask(available(who).filter(accounts::Column::Id.in_subquery(their_accounts))),
    ]
}

pub fn read_scheduled(rows: &[Row]) -> Result<Vec<Scheduled>, Error> {
    let pockets = rows.iter().map(|row| {
        Ok(Scheduled {
            id: row.text(0)?.into(),
            account_id: row.text(1)?.into(),
            missing: row.maybe_integer(2)?,
            each: row.integer(3)?,
            day: row.integer(4)?,
            since: row.text(5)?.into(),
        })
    });
    pockets.collect()
}

/// Pairs of an id and a number.
pub fn read_numbers<T: FromIterator<(String, i64)>>(rows: &[Row]) -> Result<T, Error> {
    rows.iter()
        .map(|row| Ok((row.text(0)?.into(), row.integer(1)?)))
        .collect()
}

pub fn read_ids<T: FromIterator<String>>(rows: &[Row]) -> Result<T, Error> {
    rows.iter().map(|row| Ok(row.text(0)?.into())).collect()
}

/// With the goal met there is nothing to owe. Otherwise, taking the money out later would set it
/// aside again for every month that went by.
pub fn start_tomorrow(who: &Who, pockets: &[String]) -> Statement {
    ask(Entity::update_many()
        .col_expr(Column::AutoSince, bogota_day(who.now, 1).into())
        .filter(mine(who, Column::UserId))
        .filter(Column::Id.is_in(pockets)))
}

pub fn insert_deposits(who: &Who, deposits: &[Deposit]) -> Statement {
    let row = [
        (Moved::Id, item("$[0]")),
        (Moved::UserId, owner(who)),
        (Moved::Type, "deposit".into()),
        (Moved::Origin, "schedule".into()),
        (Moved::Amount, item("$[1]")),
        (Moved::ToPocketId, item("$[2]")),
        (Moved::Date, bogota_day(who.now, 0).into()),
    ];
    build(&insert_from(row, list(json!(deposits).to_string())))
}

/// What the accounts of the incomes have, the pockets there that ask for a part, and how many times
/// each income was shared out before.
pub fn select_asking(who: &Who, incomes: &[Income]) -> Vec<Statement> {
    let their_accounts = || incomes.iter().map(|one| &one.account_id);
    vec![
        ask(available(who).filter(accounts::Column::Id.is_in(their_accounts()))),
        ask(Entity::find()
            .select_only()
            .columns([Column::Id, Column::AccountId])
            .expr(missing())
            .column(Column::IncomePercent)
            .filter(Column::AccountId.is_in(their_accounts()))
            .filter(mine(who, Column::UserId))
            .filter(Column::Status.eq("active"))
            .filter(Column::IncomePercent.gt(0))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)),
        ask(Movements::find()
            .select_only()
            .column(Moved::SourceTransactionId)
            .expr(Moved::Id.count())
            .filter(Moved::SourceTransactionId.is_in(incomes.iter().map(|one| &one.id)))
            .filter(mine(who, Moved::UserId))
            .group_by(Moved::SourceTransactionId)),
    ]
}

/// Each pocket with its account.
pub fn read_asking(rows: &[Row]) -> Result<Vec<(String, Asking)>, Error> {
    let pockets = rows.iter().map(|row| {
        let pocket = Asking {
            id: row.text(0)?.into(),
            missing: row.maybe_integer(2)?,
            percent: row.real(3)?,
        };
        Ok((row.text(1)?.into(), pocket))
    });
    pockets.collect()
}

pub fn insert_shares(who: &Who, shares: &[Share]) -> Statement {
    let row = [
        (Moved::Id, item("$[0]")),
        (Moved::UserId, owner(who)),
        (Moved::Type, "deposit".into()),
        (Moved::Origin, "income".into()),
        (Moved::Amount, item("$[1]")),
        (Moved::ToPocketId, item("$[2]")),
        (Moved::SourceTransactionId, item("$[3]")),
        (Moved::Date, bogota_day(who.now, 0).into()),
    ];
    build(&insert_from(row, list(json!(shares).to_string())))
}

/// The incomes, of those, that were shared out.
pub fn select_shared(who: &Who, incomes: &[String]) -> Statement {
    ask(Movements::find()
        .select_only()
        .distinct()
        .column(Moved::SourceTransactionId)
        .filter(Moved::SourceTransactionId.is_in(incomes))
        .filter(mine(who, Moved::UserId)))
}

/// How many movements an income made, and what each pocket still has of it.
pub fn select_given(who: &Who, income_id: &str) -> Vec<Statement> {
    let made = || {
        Movements::find()
            .select_only()
            .filter(Moved::SourceTransactionId.eq(income_id))
            .filter(mine(who, Moved::UserId))
    };
    let enters = || same(Moved::ToPocketId, Column::Id);
    let mut by_pocket = made()
        .column(Column::Id)
        .expr(pocket_balance())
        .expr(signed(enters(), Moved::Amount.into_expr()).sum())
        .group_by(Column::Id);
    QuerySelect::query(&mut by_pocket)
        .inner_join(Entity, enters().or(same(Moved::FromPocketId, Column::Id)));
    vec![ask(made().expr(Moved::Id.count())), ask(by_pocket)]
}

pub fn read_given(rows: &[Row]) -> Result<Vec<Given>, Error> {
    let pockets = rows.iter().map(|row| {
        Ok(Given {
            pocket_id: row.text(0)?.into(),
            balance: row.integer(1)?,
            given: row.integer(2)?,
        })
    });
    pockets.collect()
}

/// `count` makes its id unique when the same income is taken back again.
pub fn insert_reversal(
    who: &Who,
    income_id: &str,
    pocket_id: &str,
    amount: i64,
    count: i64,
) -> Statement {
    let id = format!("reversal:{income_id}:{pocket_id}:{count}");
    build(&insert([
        (Moved::Id, id.into()),
        (Moved::UserId, owner(who)),
        (Moved::Type, "withdrawal".into()),
        (Moved::Origin, "reversal".into()),
        (Moved::Amount, amount.into()),
        (Moved::FromPocketId, pocket_id.into()),
        (Moved::SourceTransactionId, income_id.into()),
        (Moved::Date, bogota_day(who.now, 0).into()),
    ]))
}
