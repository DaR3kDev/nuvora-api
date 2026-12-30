//! A budget is the limit of an expense category, so it has the id of the category.

use super::{all, done, saved};
use crate::caller::{Answer, Caller};
use crate::db::Database;
use crate::fields::{Fields, Whole};
use crate::http::Failure;
use crate::rules::money::MAX_AMOUNT;
use crate::{mine, owner};

const LIMIT: Whole = Whole {
    min: 1,
    max: MAX_AMOUNT,
    not_whole: "El tope debe ser un número entero.",
    small: "Escribe un tope mayor que cero.",
    large: "El tope es demasiado grande.",
};

/// How each one is doing in a month. The closest to its limit goes first.
pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let [first, last] = caller.month()?.range();
    let query = mine!(
        caller.who,
        [
            "SELECT c.id, c.name, c.monthly_limit, COALESCE(SUM(t.amount), 0) AS spent
             FROM categories c LEFT JOIN transactions t ON t.category_id = c.id AND t.user_id = c.user_id
               AND t.date BETWEEN ?3 AND ?4
             WHERE c.user_id = ", owner!(), " AND c.monthly_limit IS NOT NULL
             GROUP BY c.id ORDER BY 1.0 * spent / c.monthly_limit DESC, c.name COLLATE NOCASE"
        ],
        &first,
        &last
    );
    let names = ["id", "name", "limit", "spent"];
    Ok(all(&caller.run(vec![query]).await?[0], &names))
}

async fn set_limit<D: Database>(
    caller: &Caller<'_, D>,
    id: &str,
    limit: Option<i64>,
) -> Result<(), Failure> {
    let update = mine!(
        caller.who,
        [
            "UPDATE categories SET monthly_limit = ?4 WHERE id = ?3 AND user_id = ",
            owner!(),
            " AND type = 'expense' RETURNING id"
        ],
        id,
        limit
    );
    if caller.run(vec![update]).await?[0].is_empty() {
        return Err(Failure::said(404, "Esa categoría de gastos ya no existe."));
    }
    Ok(())
}

pub async fn save<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let limit = Fields::read(caller.request)?.whole("limit", &LIMIT)?;
    set_limit(caller, id, Some(limit)).await?;
    saved(id)
}

/// The category and its expenses stay.
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    set_limit(caller, id, None).await?;
    done()
}
