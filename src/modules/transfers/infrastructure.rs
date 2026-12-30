use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};

use super::domain::{Funds, Moved, Transfer};
use crate::infrastructure::database::entities::accounts;
use crate::infrastructure::database::entities::transfers::{Column, Entity, Relation};
use crate::infrastructure::database::query::{
    ask, build, insert as insert_row, joined, of, subquery,
};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::modules::accounts::balances::{account_balance, account_reserved};
use crate::modules::transactions::{narrow, search::Search};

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

/// The name of each of its accounts.
fn names() -> [Expr; 2] {
    ["giver", "receiver"].map(|account| of(account, accounts::Column::Name))
}

/// From the newest.
fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::Id,
        Column::Amount,
        Column::FromAccountId,
        Column::ToAccountId,
        Column::Note,
        Column::Date,
    ];
    Entity::find()
        .select_only()
        .columns(columns)
        .exprs(names())
        .join_as(JoinType::InnerJoin, Relation::From.def(), "giver")
        .join_as(JoinType::InnerJoin, Relation::To.def(), "receiver")
        .filter(mine(who, Column::UserId))
        .order_by_desc(Column::Date)
        .order_by_desc(Column::CreatedAt)
}

/// The ones between two days.
pub fn select_all(who: &Who, [first, last]: &[String; 2]) -> Statement {
    ask(select(who).filter(Column::Date.between(first, last)))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

pub fn search(who: &Who, search: &Search, max: usize) -> Statement {
    let [from, to] = names();
    let note = Column::Note.into_expr();
    let text = joined([note, Expr::val(" "), from, Expr::val(" "), to]);
    let query = select(who).limit(max as u64);
    ask(narrow(query, search, text, Column::Amount, Column::Date))
}

pub const SAVED: [&str; 5] = ["amount", "fromAccountId", "toAccountId", "note", "date"];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::Amount,
        Column::FromAccountId,
        Column::ToAccountId,
        Column::Note,
        Column::Date,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .expr(mine(who, Column::UserId))
        .filter(Column::Id.eq(id)))
}

/// What `select_saved` found, if it is the user's.
pub fn read_moved(rows: &[Row]) -> Result<Option<Moved<'_>>, Error> {
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    if row.maybe_integer(SAVED.len())? != Some(1) {
        return Ok(None);
    }
    Ok(Some(Moved {
        amount: row.integer(0)?,
        from: row.text(1)?,
        to: row.text(2)?,
    }))
}

/// The accounts that can lose money: `from`, and the one that had received the transfer.
pub fn select_funds(who: &Who, from: Option<&str>, id: &str) -> Statement {
    use accounts::Column as Account;
    let received = Entity::find()
        .select_only()
        .column(Column::ToAccountId)
        .filter(Column::Id.eq(id));
    let is_from = Account::Id.into_expr().eq(from.map(str::to_owned));
    ask(accounts::Entity::find()
        .select_only()
        .columns([Account::Id, Account::Name])
        .exprs([account_balance(), account_reserved()])
        .filter(mine(who, Account::UserId))
        .filter(
            is_from
                .clone()
                .or(Account::Id.into_expr().eq(subquery(received))),
        )
        .order_by(is_from, Order::Desc))
}

pub fn read_funds(rows: &[Row]) -> Result<Vec<Funds>, Error> {
    let funds = rows.iter().map(|row| {
        Ok(Funds {
            id: row.text(0)?.into(),
            name: row.text(1)?.into(),
            balance: row.integer(2)?,
            reserved: row.integer(3)?,
        })
    });
    funds.collect()
}

/// Everything of it that can change.
fn written(transfer: &Transfer) -> [(Column, Expr); 5] {
    [
        (Column::Amount, transfer.amount.into()),
        (Column::FromAccountId, (&transfer.from_account_id).into()),
        (Column::ToAccountId, (&transfer.to_account_id).into()),
        (Column::Note, (&transfer.note).into()),
        (Column::Date, (&transfer.date).into()),
    ]
}

pub fn insert(who: &Who, id: &str, transfer: &Transfer) -> Statement {
    let [amount, from, to, note, date] = written(transfer);
    build(&insert_row([
        (Column::Id, id.into()),
        (Column::UserId, owner(who)),
        amount,
        from,
        to,
        note,
        date,
    ]))
}

pub fn update(who: &Who, id: &str, transfer: &Transfer) -> Statement {
    build(
        Entity::update_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .values(written(transfer)),
    )
}

pub fn delete(who: &Who, id: &str) -> Statement {
    ask(Entity::delete_many()
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}
