use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ColumnTrait, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};

use super::balances::{account_balance, account_reserved};
use super::domain::{Account, Details, Pending};
use crate::infrastructure::database::entities::accounts::{Column, Entity};
use crate::infrastructure::database::entities::{
    debt_payments, debts, pockets, recurring_transactions, transactions, transfers,
};
use crate::infrastructure::database::query::{ask, build, exists, no_case, same};
use crate::infrastructure::database::transaction::{Who, insert_mine, mine};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::modules::accounts::card::Purchase;

fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::Id,
        Column::Name,
        Column::Type,
        Column::InitialBalance,
        Column::Archived,
        Column::CreditLimit,
        Column::CutoffDay,
        Column::PaymentDay,
    ];
    Entity::find()
        .select_only()
        .columns(columns)
        .expr(account_balance())
        .expr(account_reserved())
        .filter(mine(who, Column::UserId))
}

/// In the order of `select`.
pub fn read(row: &Row) -> Result<Account, Error> {
    Ok(Account {
        id: row.text(0)?.into(),
        name: row.text(1)?.into(),
        r#type: row.text(2)?.into(),
        initial_balance: row.integer(3)?,
        archived: row.integer(4)? != 0,
        credit_limit: row.maybe_integer(5)?,
        cutoff_day: row.maybe_integer(6)?,
        payment_day: row.maybe_integer(7)?,
        balance: row.integer(8)?,
        reserved: row.integer(9)?,
    })
}

pub fn select_all(who: &Who) -> Statement {
    ask(select(who).order_by(no_case(Column::Name.into_expr()), Order::Asc))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

/// Does nothing if there is already one with that id.
pub fn insert(who: &Who, id: &str, account: &Details) -> Statement {
    let row = [
        (Column::Id, id.into()),
        (Column::Name, (&account.name).into()),
        (Column::Type, account.r#type.into()),
        (Column::InitialBalance, account.initial_balance.into()),
        (Column::CreditLimit, account.credit_limit.flatten().into()),
        (Column::CutoffDay, account.cutoff_day.flatten().into()),
        (Column::PaymentDay, account.payment_day.flatten().into()),
    ];
    insert_mine(who, Column::UserId, row, None)
}

fn pockets_of(id: &str) -> Select<pockets::Entity> {
    pockets::Entity::find()
        .select_only()
        .expr(Expr::val(1))
        .filter(pockets::Column::AccountId.eq(id))
}

pub fn select_pockets(who: &Who, id: &str) -> Statement {
    ask(pockets_of(id)
        .filter(mine(who, pockets::Column::UserId))
        .limit(1))
}

/// Gives its id, or nothing if it was not possible: a card has no pockets.
pub fn update(who: &Who, id: &str, account: &Details) -> Statement {
    let mut query = Entity::update_many()
        .col_expr(Column::Name, (&account.name).into())
        .col_expr(Column::Type, account.r#type.into())
        .col_expr(Column::InitialBalance, account.initial_balance.into())
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId));
    if account.r#type == "card" {
        query = query.filter(exists(pockets_of(id)).not());
    }
    // What was not sent stays as it was.
    let days = [
        (Column::CreditLimit, account.credit_limit),
        (Column::CutoffDay, account.cutoff_day),
        (Column::PaymentDay, account.payment_day),
    ];
    for (column, sent) in days {
        if let Some(value) = sent {
            query = query.col_expr(column, value.into());
        }
    }
    build(query.into_query().returning_col(Column::Id))
}

/// Use in a query about `accounts`.
fn has_open_pockets() -> Expr {
    use pockets::Column as Pocket;
    let open = pockets::Entity::find()
        .select_only()
        .column(Pocket::Id)
        .filter(same(Pocket::AccountId, Column::Id))
        .filter(Pocket::Status.is_in(["active", "paused"]));
    exists(open)
}

/// Use in a query about `accounts`.
fn repeats() -> Expr {
    use recurring_transactions::Column as Rule;
    let active = recurring_transactions::Entity::find()
        .select_only()
        .column(Rule::Id)
        .filter(same(Rule::AccountId, Column::Id))
        .filter(Rule::Active.eq(true));
    exists(active)
}

pub fn select_pending(who: &Who, id: &str) -> Statement {
    ask(Entity::find()
        .select_only()
        .exprs([account_balance(), has_open_pockets(), repeats()])
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}

pub fn read_pending(row: &Row) -> Result<Pending, Error> {
    Ok(Pending {
        balance: row.integer(0)?,
        has_open_pockets: row.integer(1)? != 0,
        repeats: row.integer(2)? != 0,
    })
}

/// In the same step as it looks, so nothing can be added in between.
pub fn set_archived(who: &Who, id: &str, archived: bool) -> Statement {
    let mut query = Entity::update_many()
        .col_expr(Column::Archived, archived.into())
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId));
    if archived {
        query = query
            .filter(account_balance().eq(0))
            .filter(has_open_pockets().not())
            .filter(repeats().not());
    }
    ask(query)
}

/// What can still be waiting for a statement: the ones since a day, and the ones in installments.
pub fn select_purchases(who: &Who, id: &str, since: &str) -> Statement {
    use transactions::Column;
    ask(transactions::Entity::find()
        .select_only()
        .columns([Column::Date, Column::Amount, Column::Installments])
        .filter(Column::AccountId.eq(id))
        .filter(mine(who, Column::UserId))
        .filter(Column::Type.eq("expense"))
        .filter(Column::Installments.gt(1).or(Column::Date.gte(since))))
}

pub fn read_purchase(row: &Row) -> Result<Purchase, Error> {
    Ok(Purchase {
        date: row.text(0)?.into(),
        amount: row.integer(1)?,
        installments: row.integer(2)?,
    })
}

/// Whether nothing has that account in the column.
fn is_free(column: impl ColumnTrait, id: &str) -> Expr {
    let users = Query::select()
        .expr(Expr::val(1))
        .from(column.entity_name())
        .and_where(column.eq(id))
        .take();
    Expr::not_exists(users)
}

/// Gives its id, or nothing if something uses it.
pub fn delete_unused(who: &Who, id: &str) -> Statement {
    build(
        Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .filter(is_free(transactions::Column::AccountId, id))
            .filter(is_free(pockets::Column::AccountId, id))
            .filter(is_free(debts::Column::AccountId, id))
            .filter(is_free(debt_payments::Column::AccountId, id))
            .filter(is_free(recurring_transactions::Column::AccountId, id))
            .filter(is_free(transfers::Column::FromAccountId, id))
            .filter(is_free(transfers::Column::ToAccountId, id))
            .into_query()
            .returning_col(Column::Id),
    )
}
