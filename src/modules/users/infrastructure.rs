use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect, QueryTrait};

use super::domain::{Changes, User, fold};
use crate::infrastructure::database::entities::users::{Column, Entity};
use crate::infrastructure::database::entities::{
    accounts, categories, credentials, debt_payments, debts, pocket_movements, pockets, quiet_days,
    recovery_codes, recurring_transactions, salary_parts, salary_plans, sessions, transactions,
    transfers,
};
use crate::infrastructure::database::query::{ask, build};
use crate::infrastructure::database::transaction::{Who, owner};
use crate::infrastructure::database::{Error, Row, Statement};

/// The columns that `read` expects, in its order.
pub const COLUMNS: [Column; 7] = [
    Column::Id,
    Column::Name,
    Column::Username,
    Column::Image,
    Column::MonthStart,
    Column::CreatedAt,
    Column::UpdatedAt,
];

pub fn read(row: &Row) -> Result<User, Error> {
    Ok(User {
        id: row.text(0)?.into(),
        name: row.text(1)?.into(),
        username: row.maybe_text(2)?.map(Into::into),
        image: row.maybe_text(3)?.map(Into::into),
        month_start: row.integer(4)?,
        created_at: row.integer(5)?,
        updated_at: row.integer(6)?,
    })
}

/// The hash of the password of whoever has that session.
pub fn select_password(token: &str) -> Statement {
    use credentials::Column;
    let theirs = sessions::Entity::find()
        .select_only()
        .column(sessions::Column::UserId)
        .filter(sessions::Column::Token.eq(token));
    ask(credentials::Entity::find()
        .select_only()
        .column(Column::Password)
        .filter(Column::UserId.in_subquery(theirs.into_query()))
        .filter(Column::ProviderId.eq("credential"))
        .filter(Column::Password.is_not_null()))
}

/// Something if the session is still open and the password is still that one.
pub fn select_confirmed(who: &Who, hash: &str) -> Statement {
    use credentials::Column;
    ask(credentials::Entity::find()
        .select_only()
        .column(Column::Id)
        .filter(Column::UserId.into_expr().eq(owner(who)))
        .filter(Column::ProviderId.eq("credential"))
        .filter(Column::Password.eq(hash)))
}

/// Gives their id, or nothing if the session had ended.
pub fn update(who: &Who, changes: &Changes) -> Statement {
    // What was not sent stays as it was.
    let sent: [(Column, Option<Expr>); 4] = [
        (Column::Name, changes.name.as_ref().map(Expr::val)),
        (
            Column::Username,
            changes
                .username
                .as_deref()
                .map(|name| Expr::val(fold(name))),
        ),
        (Column::Image, changes.image.clone().map(Expr::val)),
        (Column::MonthStart, changes.month_start.map(Expr::val)),
    ];
    let mut query = Entity::update_many()
        .col_expr(Column::UpdatedAt, who.now.into())
        .filter(Column::Id.into_expr().eq(owner(who)));
    for (column, value) in sent {
        if let Some(value) = value {
            query = query.col_expr(column, value);
        }
    }
    build(query.into_query().returning_col(Column::Id))
}

pub fn save_password(user_id: &str, hash: &str, now: i64) -> Statement {
    use credentials::Column;
    ask(credentials::Entity::update_many()
        .col_expr(Column::Password, hash.into())
        .col_expr(Column::UpdatedAt, now.into())
        .filter(Column::UserId.eq(user_id))
        .filter(Column::ProviderId.eq("credential")))
}

/// Everything of a user in the table of that column.
fn forget(column: impl ColumnTrait, user_id: &str) -> Statement {
    build(
        Query::delete()
            .from_table(column.entity_name())
            .and_where(column.eq(user_id)),
    )
}

/// The user and everything they recorded. Each one goes before the tables it points to, and the
/// user goes last.
pub fn delete(user_id: &str) -> Vec<Statement> {
    vec![
        forget(debt_payments::Column::UserId, user_id),
        forget(debts::Column::UserId, user_id),
        forget(pocket_movements::Column::UserId, user_id),
        forget(salary_parts::Column::UserId, user_id),
        forget(salary_plans::Column::UserId, user_id),
        forget(transfers::Column::UserId, user_id),
        forget(recurring_transactions::Column::UserId, user_id),
        forget(transactions::Column::UserId, user_id),
        forget(pockets::Column::UserId, user_id),
        forget(categories::Column::UserId, user_id),
        forget(accounts::Column::UserId, user_id),
        forget(quiet_days::Column::UserId, user_id),
        forget(recovery_codes::Column::UserId, user_id),
        forget(sessions::Column::UserId, user_id),
        forget(credentials::Column::UserId, user_id),
        forget(Column::Id, user_id),
    ]
}
