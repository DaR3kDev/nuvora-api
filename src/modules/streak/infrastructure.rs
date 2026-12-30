use sea_orm::sea_query::{Expr, ExprTrait, Func, UnionType};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect, QueryTrait};

use crate::infrastructure::database::Statement;
use crate::infrastructure::database::entities::{quiet_days, transactions};
use crate::infrastructure::database::query::{build, joined};
use crate::infrastructure::database::transaction::{Who, insert_mine, mine};

/// The days since `since` with something. What Nuvora wrote by itself, or read from a file, is not
/// something the person did that day.
pub fn select_days(who: &Who, since: &str, today: &str) -> Statement {
    use transactions::Column;
    let id = || Func::cust("substr").arg(Column::Id.into_expr());
    let by_itself = joined([Expr::val("_"), Column::Date.into_expr()]);
    let quiet = quiet_days::Entity::find()
        .select_only()
        .column(quiet_days::Column::Date)
        .filter(mine(who, quiet_days::Column::UserId))
        .filter(quiet_days::Column::Date.gte(since));
    build(
        transactions::Entity::find()
            .select_only()
            .column(Column::Date)
            .filter(mine(who, Column::UserId))
            .filter(Column::Date.between(since, today))
            .filter(Expr::from(id().arg(-11)).ne(by_itself))
            .filter(Expr::from(id().arg(1).arg(7)).ne("import_"))
            .into_query()
            .union(UnionType::Distinct, quiet.into_query()),
    )
}

pub fn insert_quiet(who: &Who, date: &str) -> Statement {
    use quiet_days::Column;
    insert_mine(who, Column::UserId, [(Column::Date, date.into())], None)
}
