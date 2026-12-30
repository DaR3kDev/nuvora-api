use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::caller::{Answer, Caller};
use crate::db::{Database, Row};
use crate::http::Failure;
use crate::rules::percent::split_salary;
use crate::{mine, owner};

/// What was spent in the categories of a part, highest first, plus the money saved in its pockets.
fn status(expenses: &[Row], part: Option<&str>, net: i64) -> Result<Value, Failure> {
    // Taking out older savings does not make this month's savings negative.
    let pocketed = net.max(0);
    let mut used = pocketed;
    let mut categories = vec![];
    for row in expenses {
        if row.maybe_text(3)? == part {
            used += row.integer(2)?;
            categories.push(row.json(&["id", "name", "total"]));
        }
    }
    Ok(json!({ "used": used, "pocketed": pocketed, "categories": categories }))
}

/// Net money that entered each pocket. Moving it from one to another counts in both.
fn net_of(movements: &[Row]) -> Result<HashMap<&str, i64>, Failure> {
    let mut net = HashMap::new();
    for row in movements {
        let total = row.integer(2)?;
        if let Some(from) = row.maybe_text(0)? {
            *net.entry(from).or_default() -= total;
        }
        if let Some(to) = row.maybe_text(1)? {
            *net.entry(to).or_default() += total;
        }
    }
    Ok(net)
}

/// The plan of the user and how each part is doing in a month.
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let [first, last] = caller.month()?.range();
    let who = &caller.who;
    let answers = caller
        .run(vec![
            mine!(who, ["SELECT salary FROM salary_plans WHERE user_id = ", owner!()]),
            mine!(
                who,
                ["SELECT id, name, percent, kind, pocket_id FROM salary_parts WHERE user_id = ", owner!(), " ORDER BY position"]
            ),
            mine!(
                who,
                ["SELECT id, salary_part FROM categories WHERE salary_part IS NOT NULL AND user_id = ", owner!()]
            ),
            mine!(
                who,
                [
                    "SELECT COALESCE(SUM(amount), 0) FROM transactions
                     WHERE type = 'income' AND date BETWEEN ?3 AND ?4 AND user_id = ", owner!()
                ],
                &first,
                &last
            ),
            mine!(
                who,
                [
                    "SELECT from_pocket_id, to_pocket_id, SUM(amount) FROM pocket_movements
                     WHERE date BETWEEN ?3 AND ?4 AND user_id = ", owner!(), " GROUP BY from_pocket_id, to_pocket_id"
                ],
                &first,
                &last
            ),
            mine!(
                who,
                [
                    "SELECT c.id, c.name, SUM(t.amount) AS total, c.salary_part
                     FROM transactions t JOIN categories c ON c.id = t.category_id
                     WHERE t.type = 'expense' AND t.date BETWEEN ?3 AND ?4 AND t.user_id = ", owner!(),
                    " GROUP BY c.id ORDER BY total DESC"
                ],
                &first,
                &last
            ),
        ])
        .await?;
    let (salary, parts, classified) = (answers[0].first(), &answers[1], &answers[2]);
    let (income, movements, expenses) = (answers[3][0].integer(0)?, &answers[4], &answers[5]);
    let total = match salary {
        Some(row) => row.maybe_integer(0)?.unwrap_or(income),
        None => 0,
    };
    let percents = parts
        .iter()
        .map(|part| part.real(2))
        .collect::<Result<Vec<_>, _>>()?;
    let assigned = split_salary(total, &percents);

    // Pockets no part asks for count in the savings part without one, when there is only one.
    let net = net_of(movements)?;
    let (mut chosen, mut open) = (HashSet::new(), vec![]);
    for part in parts {
        match part.maybe_text(4)? {
            Some(pocket) => _ = chosen.insert(pocket),
            None if part.text(3)? == "save" => open.push(part.text(0)?),
            None => {}
        }
    }
    let rest = net
        .iter()
        .filter(|(pocket, _)| !chosen.contains(*pocket))
        .map(|(_, net)| net)
        .sum();
    let rest_part = match open[..] {
        [only] => Some(only),
        _ => None,
    };

    let (mut written, mut going) = (vec![], vec![]);
    for (part, assigned) in parts.iter().zip(assigned) {
        let id = part.text(0)?;
        let own = match part.maybe_text(4)? {
            Some(pocket) => net.get(pocket).copied().unwrap_or(0),
            None if rest_part == Some(id) => rest,
            None => 0,
        };
        let mut status = status(expenses, Some(id), own)?;
        for (name, value) in [
            ("id", json!(id)),
            ("name", json!(part.text(1)?)),
            ("kind", json!(part.text(3)?)),
            ("assigned", json!(assigned)),
        ] {
            status[name] = value;
        }
        going.push(status);

        let mut one = part.json(&["id", "name", "percent", "kind", "pocketId"]);
        one["categoryIds"] = classified
            .iter()
            .filter(|row| row.text(1).is_ok_and(|part| part == id))
            .map(|row| row.text(0))
            .collect::<Result<Value, _>>()?;
        written.push(one);
    }
    let plan = match salary {
        Some(row) => json!({ "salary": row.maybe_integer(0)?, "parts": written }),
        None => Value::Null,
    };
    Ok(json!({
        "plan": plan, "total": total, "parts": going,
        "unassigned": status(expenses, None, if rest_part.is_some() { 0 } else { rest })?,
    }))
}
