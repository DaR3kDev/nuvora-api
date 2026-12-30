//! What the other modules ask of an account before moving money in it.

use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect};

use super::domain::AccountError;
use crate::infrastructure::database::entities::accounts::{Column, Entity};
use crate::infrastructure::database::query::ask;
use crate::infrastructure::database::transaction::{Who, mine};
use crate::infrastructure::database::{Row, Statement};
use crate::shared::Failure;

/// Asks for the accounts that `check` looks at. The same one twice is one.
pub fn select(who: &Who, one: Option<&str>, other: Option<&str>) -> Statement {
    let columns = [Column::Id, Column::Name, Column::Archived, Column::Type];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .filter(Column::Id.is_in(one.into_iter().chain(other)))
        .filter(mine(who, Column::UserId)))
}

/// They must belong to the user, and be in use: nobody would see money in an archived one. A record
/// can stay in the ones it already had (`kept`), so its history can be corrected.
pub fn check(rows: &[Row], count: usize, kept: &[&str]) -> Result<(), Failure> {
    if rows.len() < count {
        return Err(AccountError::NotTheirs.into());
    }
    for row in rows {
        if row.integer(2)? != 0 && !kept.contains(&row.text(0)?) {
            return Err(AccountError::Archived(row.text(1)?.into()).into());
        }
    }
    Ok(())
}
