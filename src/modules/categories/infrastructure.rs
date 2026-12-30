use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ColumnTrait, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};

use super::domain::Category;
use crate::infrastructure::database::Statement;
use crate::infrastructure::database::entities::categories::{Column, Entity};
use crate::infrastructure::database::entities::{
    recurring_transactions, salary_parts, transactions,
};
use crate::infrastructure::database::query::{ask, build, case, exists, no_case};
use crate::infrastructure::database::transaction::{Who, insert_mine, mine};

pub const NAMES: [&str; 5] = ["id", "name", "type", "icon", "salaryPartId"];

fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::Id,
        Column::Name,
        Column::Type,
        Column::Icon,
        Column::SalaryPart,
    ];
    Entity::find()
        .select_only()
        .columns(columns)
        .filter(mine(who, Column::UserId))
}

/// Whether the part can be used: it is the user's, or there is none.
fn part_is_theirs(who: &Who, part: Option<&String>) -> Expr {
    let Some(part) = part else {
        return Expr::val(true);
    };
    exists(
        salary_parts::Entity::find()
            .select_only()
            .column(salary_parts::Column::Id)
            .filter(salary_parts::Column::Id.eq(part))
            .filter(mine(who, salary_parts::Column::UserId)),
    )
}

fn is_unused(id: &str) -> Expr {
    let recorded = transactions::Entity::find()
        .select_only()
        .column(transactions::Column::Id)
        .filter(transactions::Column::CategoryId.eq(id));
    let repeated = recurring_transactions::Entity::find()
        .select_only()
        .column(recurring_transactions::Column::Id)
        .filter(recurring_transactions::Column::CategoryId.eq(id));
    exists(recorded).not().and(exists(repeated).not())
}

pub fn select_all(who: &Who) -> Statement {
    ask(select(who).order_by(no_case(Column::Name.into_expr()), Order::Asc))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

/// Gives nothing when there is a part and it is not the user's.
pub fn select_part(who: &Who, part: Option<&String>) -> Statement {
    build(
        Query::select()
            .expr(Expr::val(1))
            .and_where(part_is_theirs(who, part)),
    )
}

/// Does nothing if there is already one with that id.
pub fn insert(who: &Who, id: &str, category: &Category) -> Statement {
    let part = category.salary_part_id.as_ref();
    let row = [
        (Column::Id, id.into()),
        (Column::Name, (&category.name).into()),
        (Column::Type, category.r#type.into()),
        (Column::Icon, (&category.icon).into()),
        (Column::SalaryPart, part.cloned().into()),
    ];
    insert_mine(who, Column::UserId, row, Some(part_is_theirs(who, part)))
}

/// Changing the type of a used one would contradict its movements. An income has no budget.
/// Gives its id, or nothing if it was not possible.
pub fn update(who: &Who, id: &str, category: &Category) -> Statement {
    let part = category.salary_part_id.as_ref();
    let limit = case(
        Expr::val(category.r#type).eq("income"),
        Expr::null(),
        Column::MonthlyLimit.into_expr(),
    );
    build(
        Entity::update_many()
            .col_expr(Column::Name, (&category.name).into())
            .col_expr(Column::Type, category.r#type.into())
            .col_expr(Column::Icon, (&category.icon).into())
            .col_expr(Column::SalaryPart, part.cloned().into())
            .col_expr(Column::MonthlyLimit, limit)
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .filter(part_is_theirs(who, part))
            .filter(Column::Type.eq(category.r#type).or(is_unused(id)))
            .into_query()
            .returning_col(Column::Id),
    )
}

/// Gives its id, or nothing if something uses it.
pub fn delete_unused(who: &Who, id: &str) -> Statement {
    build(
        Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .filter(is_unused(id))
            .into_query()
            .returning_col(Column::Id),
    )
}
