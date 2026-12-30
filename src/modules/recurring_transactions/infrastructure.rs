use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};
use serde_json::json;

use super::domain::{Current, Recurring, Rule};
use crate::infrastructure::database::entities::recurring_transactions::{Column, Entity, Relation};
use crate::infrastructure::database::entities::{accounts, categories, transactions};
use crate::infrastructure::database::query::{
    ask, build, insert as insert_row, insert_from, item, joined, list,
};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};

pub const NAMES: [&str; 13] = [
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

fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::Id,
        Column::Type,
        Column::Amount,
        Column::AccountId,
        Column::CategoryId,
        Column::Note,
        Column::NextDate,
        Column::Frequency,
        Column::StartDate,
        Column::Active,
    ];
    Entity::find()
        .select_only()
        .columns(columns)
        .column(accounts::Column::Name)
        .columns([categories::Column::Name, categories::Column::Icon])
        .join(JoinType::InnerJoin, Relation::Account.def())
        .join(JoinType::InnerJoin, Relation::Category.def())
        .filter(mine(who, Column::UserId))
}

pub fn select_all(who: &Who) -> Statement {
    ask(select(who)
        .order_by_asc(Column::NextDate)
        .order_by_asc(Column::Id))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

pub const SAVED: [&str; 7] = [
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "frequency",
    "active?",
];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::Type,
        Column::Amount,
        Column::AccountId,
        Column::CategoryId,
        Column::Note,
        Column::Frequency,
        Column::Active,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .expr(mine(who, Column::UserId))
        .filter(Column::Id.eq(id)))
}

pub fn select_current(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::AccountId,
        Column::Frequency,
        Column::Active,
        Column::StartDate,
        Column::NextDate,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}

pub fn read_current(row: &Row) -> Result<Current, Error> {
    Ok(Current {
        account_id: row.text(0)?.into(),
        frequency: row.text(1)?.into(),
        active: row.integer(2)? != 0,
        start: row.text(3)?.into(),
        next: row.text(4)?.into(),
    })
}

/// Everything of it that can change.
fn written(rule: &Recurring, start: &str, next: &str) -> [(Column, Expr); 9] {
    let what = &rule.what;
    [
        (Column::Type, what.r#type.into()),
        (Column::Amount, what.amount.into()),
        (Column::AccountId, (&what.account_id).into()),
        (Column::CategoryId, (&what.category_id).into()),
        (Column::Note, (&what.note).into()),
        (Column::Frequency, rule.frequency.into()),
        (Column::Active, rule.active.into()),
        (Column::StartDate, start.into()),
        (Column::NextDate, next.into()),
    ]
}

pub fn insert(who: &Who, id: &str, rule: &Recurring) -> Statement {
    let [
        kind,
        amount,
        account,
        category,
        note,
        frequency,
        active,
        start,
        next,
    ] = written(rule, &rule.date, &rule.date);
    build(&insert_row([
        (Column::Id, id.into()),
        (Column::UserId, owner(who)),
        kind,
        amount,
        account,
        category,
        note,
        frequency,
        active,
        start,
        next,
    ]))
}

pub fn update(who: &Who, id: &str, rule: &Recurring, start: &str, next: &str) -> Statement {
    build(
        Entity::update_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .values(written(rule, start, next)),
    )
}

/// Gives its id if it was there.
pub fn delete(who: &Who, id: &str) -> Statement {
    build(
        Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .returning_col(Column::Id),
    )
}

/// The ones with something to record up to `today`, by date.
pub fn select_due(who: &Who, today: &str) -> Statement {
    let columns = [
        Column::Id,
        Column::Type,
        Column::Amount,
        Column::AccountId,
        Column::Frequency,
        Column::StartDate,
        Column::NextDate,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .filter(mine(who, Column::UserId))
        .filter(Column::Active.eq(true))
        .filter(Column::NextDate.lte(today))
        .order_by_asc(Column::NextDate)
        .order_by_asc(Column::Id))
}

pub fn read_rules(rows: &[Row]) -> Result<Vec<Rule>, Error> {
    let rules = rows.iter().map(|row| {
        Ok(Rule {
            id: row.text(0)?.into(),
            r#type: row.text(1)?.into(),
            amount: row.integer(2)?,
            account_id: row.text(3)?.into(),
            frequency: row.text(4)?.into(),
            start: row.text(5)?.into(),
            next: row.text(6)?.into(),
        })
    });
    rules.collect()
}

/// `moves` are the ids of the rules, with the next date of each one.
pub fn move_on(who: &Who, moves: &[(&str, String)]) -> Statement {
    let next = list(json!(moves).to_string())
        .expr(item("$[1]"))
        .and_where(item("$[0]").eq(Column::Id.into_expr()))
        .take();
    ask(Entity::update_many()
        .col_expr(Column::NextDate, next.into())
        .filter(mine(who, Column::UserId))
        .filter(Column::Id.is_in(moves.iter().map(|(id, _)| *id))))
}

/// `days` are the ids of the rules, with a day to record. Gives the ids of the ones that were not
/// there, which are the ones of `Rule::movement_id`.
pub fn insert_movements(who: &Who, days: &[(&str, String)]) -> Statement {
    use transactions::Column as New;
    let id = joined([Column::Id.into_expr(), Expr::val("_"), item("$[1]")]);
    let row = [
        (New::Id, id),
        (New::UserId, Column::UserId.into_expr()),
        (New::Type, Column::Type.into_expr()),
        (New::Amount, Column::Amount.into_expr()),
        (New::AccountId, Column::AccountId.into_expr()),
        (New::CategoryId, Column::CategoryId.into_expr()),
        (New::Note, Column::Note.into_expr()),
        (New::Date, item("$[1]")),
    ];
    let source = list(json!(days).to_string())
        .inner_join(Entity, Column::Id.into_expr().eq(item("$[0]")))
        .and_where(mine(who, Column::UserId))
        .take();
    build(
        insert_from(row, source)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col(New::Id),
    )
}
