use serde_json::json;

use crate::caller::{Answer, Caller};
use crate::db::Database;
use crate::records::balances::{account_balance, account_reserved};
use crate::{mine, owner};

/// What there is now, and what came in and went out in a month.
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let [first, last] = caller.month()?.range();
    let who = &caller.who;
    let answers = caller
        .run(vec![
            mine!(
                who,
                [
                    "SELECT COALESCE(SUM(",
                    account_balance!(),
                    "), 0), COALESCE(SUM(",
                    account_reserved!(),
                    "), 0), count(*)
                     FROM accounts WHERE user_id = ",
                    owner!()
                ]
            ),
            mine!(
                who,
                [
                    "SELECT COALESCE(SUM(amount) FILTER (WHERE type = 'income'), 0),
                       COALESCE(SUM(amount) FILTER (WHERE type = 'expense'), 0)
                     FROM transactions WHERE date BETWEEN ?3 AND ?4 AND user_id = ",
                    owner!()
                ],
                &first,
                &last
            ),
            mine!(
                who,
                [
                    "SELECT c.id, c.name, c.icon, SUM(t.amount) AS total
                     FROM transactions t JOIN categories c ON c.id = t.category_id
                     WHERE t.date BETWEEN ?3 AND ?4 AND t.type = 'expense' AND t.user_id = ",
                    owner!(),
                    " GROUP BY c.id ORDER BY total DESC"
                ],
                &first,
                &last
            ),
        ])
        .await?;
    let (money, month) = (&answers[0][0], &answers[1][0]);
    let by_category: serde_json::Value = answers[2]
        .iter()
        .map(|row| row.json(&["id", "name", "icon", "total"]))
        .collect();
    Ok(json!({
        "balance": money.integer(0)?, "reserved": money.integer(1)?, "accountCount": money.integer(2)?,
        "income": month.integer(0)?, "expense": month.integer(1)?, "expensesByCategory": by_category,
    }))
}
