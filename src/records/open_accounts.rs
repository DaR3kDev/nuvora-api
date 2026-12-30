use crate::caller::Who;
use crate::db::{Row, Statement};
use crate::http::Failure;
use crate::{mine, owner};

/// Asks for the accounts that `check` looks at. The same one twice is one.
pub fn select(who: &Who, one: Option<&str>, other: Option<&str>) -> Statement {
    mine!(
        who,
        [
            "SELECT id, name, archived, type FROM accounts WHERE id IN (?3, ?4) AND user_id = ",
            owner!()
        ],
        one,
        other
    )
}

/// They must belong to the user, and be in use: nobody would see money in an archived one. A record
/// can stay in the ones it already had (`kept`), so its history can be corrected.
pub fn check(rows: &[Row], count: usize, kept: &[&str]) -> Result<(), Failure> {
    if rows.len() < count {
        return Err(Failure::said(400, "Elige una de tus cuentas."));
    }
    for row in rows {
        if row.integer(2)? != 0 && !kept.contains(&row.text(0)?) {
            let name = row.text(1)?;
            return Err(Failure::told(
                409,
                format!("«{name}» está archivada. Reactívala para usarla."),
            ));
        }
    }
    Ok(())
}
