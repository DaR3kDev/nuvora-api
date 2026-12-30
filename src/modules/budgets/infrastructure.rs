use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait};

use crate::infrastructure::database::Statement;
use crate::infrastructure::database::entities::categories::{Column, Entity};
use crate::infrastructure::database::entities::transactions;
use crate::infrastructure::database::query::{ask, build, no_case, or_zero, same};
use crate::infrastructure::database::transaction::{Who, mine};

pub const NAMES: [&str; 4] = ["id", "name", "limit", "spent"];

/// How each one is doing between two days. The closest to its limit goes first.
pub fn select_all(who: &Who, [first, last]: &[String; 2]) -> Statement {
    let spent = || or_zero(transactions::Column::Amount.sum());
    let mut query = Entity::find()
        .select_only()
        .columns([Column::Id, Column::Name, Column::MonthlyLimit])
        .expr(spent())
        .filter(mine(who, Column::UserId))
        .filter(Column::MonthlyLimit.is_not_null())
        .group_by(Column::Id)
        .order_by(
            Expr::val(1.0)
                .mul(spent())
                .div(Column::MonthlyLimit.into_expr()),
            Order::Desc,
        )
        .order_by(no_case(Column::Name.into_expr()), Order::Asc);
    QuerySelect::query(&mut query).left_join(
        transactions::Entity,
        same(transactions::Column::CategoryId, Column::Id)
            .and(same(transactions::Column::UserId, Column::UserId))
            .and(transactions::Column::Date.between(first, last)),
    );
    ask(query)
}

/// Gives its id, or nothing if there is no such category.
pub fn set_limit(who: &Who, id: &str, limit: Option<i64>) -> Statement {
    build(
        Entity::update_many()
            .col_expr(Column::MonthlyLimit, limit.into())
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .filter(Column::Type.eq("expense"))
            .into_query()
            .returning_col(Column::Id),
    )
}
