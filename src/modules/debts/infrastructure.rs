use std::collections::HashMap;

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait};
use serde_json::Value;

use super::domain::{Debt, Owed, Payment};
use crate::infrastructure::database::entities::debt_payments::{self, Column as Paid};
use crate::infrastructure::database::entities::debts::{Column, Entity};
use crate::infrastructure::database::query::{
    ask, build, insert as insert_row, or_zero, same, subquery,
};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};

/// From the newest: the debts, and the payments of all of them.
pub fn select_all(who: &Who) -> Vec<Statement> {
    let columns = [
        Column::Id,
        Column::Kind,
        Column::Person,
        Column::Amount,
        Column::AccountId,
        Column::Note,
        Column::Date,
        Column::DueDate,
    ];
    let of_payments = [
        Paid::Id,
        Paid::Amount,
        Paid::AccountId,
        Paid::Date,
        Paid::DebtId,
    ];
    vec![
        ask(Entity::find()
            .select_only()
            .columns(columns)
            .filter(mine(who, Column::UserId))
            .order_by_desc(Column::Date)
            .order_by_desc(Column::CreatedAt)),
        ask(debt_payments::Entity::find()
            .select_only()
            .columns(of_payments)
            .filter(mine(who, Paid::UserId))
            .order_by_desc(Paid::Date)
            .order_by_desc(Paid::CreatedAt)),
    ]
}

/// Each debt with its own payments.
pub fn read_all(debts: &[Row], payments: &[Row]) -> Result<Value, Error> {
    let mut by_debt: HashMap<&str, (i64, Vec<Value>)> = HashMap::new();
    for row in payments {
        let (paid, own) = by_debt.entry(row.text(4)?).or_default();
        *paid += row.integer(1)?;
        own.push(row.json(&["id", "amount", "accountId", "date"]));
    }
    let names = [
        "id",
        "kind",
        "person",
        "amount",
        "accountId",
        "note",
        "date",
        "dueDate",
    ];
    let debts = debts.iter().map(|row| {
        let mut debt = row.json(&names);
        let (paid, own) = by_debt.remove(row.text(0)?).unwrap_or_default();
        debt["paid"] = paid.into();
        debt["payments"] = own.into();
        Ok(debt)
    });
    debts.collect()
}

/// The one of the user.
pub fn select_owed(who: &Who, id: &str) -> Statement {
    let paid = debt_payments::Entity::find()
        .select_only()
        .expr(Paid::Amount.sum())
        .filter(same(Paid::DebtId, Column::Id));
    ask(Entity::find()
        .select_only()
        .columns([Column::Amount, Column::AccountId])
        .expr(or_zero(subquery(paid)))
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}

pub fn read_owed(row: &Row) -> Result<Owed, Error> {
    Ok(Owed {
        amount: row.integer(0)?,
        account_id: row.maybe_text(1)?.map(Into::into),
        paid: row.integer(2)?,
    })
}

pub const SAVED: [&str; 7] = [
    "kind",
    "person",
    "amount",
    "accountId",
    "date",
    "dueDate",
    "note",
];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::Kind,
        Column::Person,
        Column::Amount,
        Column::AccountId,
        Column::Date,
        Column::DueDate,
        Column::Note,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .expr(mine(who, Column::UserId))
        .filter(Column::Id.eq(id)))
}

/// Everything of it that can change.
fn written(debt: &Debt) -> [(Column, Expr); 7] {
    [
        (Column::Kind, debt.kind.into()),
        (Column::Person, (&debt.person).into()),
        (Column::Amount, debt.amount.into()),
        (Column::AccountId, debt.account_id.clone().into()),
        (Column::Date, (&debt.date).into()),
        (Column::DueDate, debt.due_date.clone().into()),
        (Column::Note, (&debt.note).into()),
    ]
}

pub fn insert(who: &Who, id: &str, debt: &Debt) -> Statement {
    let [kind, person, amount, account, date, due, note] = written(debt);
    build(&insert_row([
        (Column::Id, id.into()),
        (Column::UserId, owner(who)),
        kind,
        person,
        amount,
        account,
        date,
        due,
        note,
    ]))
}

pub fn update(who: &Who, id: &str, debt: &Debt) -> Statement {
    build(
        Entity::update_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .values(written(debt)),
    )
}

/// Its payments and then the debt, which gives its id if it was there.
pub fn delete(who: &Who, id: &str) -> Vec<Statement> {
    vec![
        ask(debt_payments::Entity::delete_many()
            .filter(Paid::DebtId.eq(id))
            .filter(mine(who, Paid::UserId))),
        build(
            Entity::delete_many()
                .filter(Column::Id.eq(id))
                .filter(mine(who, Column::UserId))
                .into_query()
                .returning_col(Column::Id),
        ),
    ]
}

pub const SAVED_PAYMENT: [&str; 4] = ["amount", "accountId", "date", "debtId"];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved_payment(who: &Who, id: &str) -> Statement {
    ask(debt_payments::Entity::find()
        .select_only()
        .columns([Paid::Amount, Paid::AccountId, Paid::Date, Paid::DebtId])
        .expr(mine(who, Paid::UserId))
        .filter(Paid::Id.eq(id)))
}

/// The one of the user, in that debt.
pub fn select_payment(who: &Who, debt_id: &str, id: &str) -> Statement {
    ask(debt_payments::Entity::find()
        .select_only()
        .columns([Paid::Amount, Paid::AccountId, Paid::Date])
        .filter(Paid::Id.eq(id))
        .filter(Paid::DebtId.eq(debt_id))
        .filter(mine(who, Paid::UserId)))
}

pub fn read_payment(row: &Row) -> Result<Payment, Error> {
    Ok(Payment {
        amount: row.integer(0)?,
        account_id: row.maybe_text(1)?.map(Into::into),
        date: row.text(2)?.into(),
    })
}

pub fn insert_payment(who: &Who, debt_id: &str, id: &str, payment: &Payment) -> Statement {
    build(&insert_row([
        (Paid::Id, id.into()),
        (Paid::UserId, owner(who)),
        (Paid::DebtId, debt_id.into()),
        (Paid::Amount, payment.amount.into()),
        (Paid::AccountId, payment.account_id.clone().into()),
        (Paid::Date, (&payment.date).into()),
    ]))
}

pub fn update_payment(who: &Who, id: &str, payment: &Payment) -> Statement {
    ask(debt_payments::Entity::update_many()
        .col_expr(Paid::Amount, payment.amount.into())
        .col_expr(Paid::AccountId, payment.account_id.clone().into())
        .col_expr(Paid::Date, (&payment.date).into())
        .filter(Paid::Id.eq(id))
        .filter(mine(who, Paid::UserId)))
}

/// Gives its id if it was there.
pub fn delete_payment(who: &Who, debt_id: &str, id: &str) -> Statement {
    build(
        debt_payments::Entity::delete_many()
            .filter(Paid::Id.eq(id))
            .filter(Paid::DebtId.eq(debt_id))
            .filter(mine(who, Paid::UserId))
            .into_query()
            .returning_col(Paid::Id),
    )
}
