//! Days in a row with something written down.

use std::collections::HashSet;

use serde_json::json;

use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, NOT_A_DAY};
use crate::http::Failure;
use crate::rules::{bogota_day, days_before, is_day};
use crate::{mine, owner};

/// Days to look back. Almost nobody needs the second one, which is the longest that is counted.
const WINDOWS: [i64; 2] = [60, 1100];

/// The days since `since` with something. What Nuvora wrote by itself, or read from a file, is not
/// something the person did that day.
fn select(who: &Who, since: &str, today: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT date FROM transactions WHERE user_id = ",
            owner!(),
            " AND date BETWEEN ?3 AND ?4
               AND substr(id, -11) <> '_' || date AND substr(id, 1, 7) <> 'import_'
             UNION SELECT date FROM quiet_days WHERE user_id = ",
            owner!(),
            " AND date >= ?3"
        ],
        since,
        today
    )
}

/// How many up to `today`, and whether today is one of them. Without it, the streak lasts until
/// midnight.
fn count(rows: &[Row], today: &str) -> Result<(i64, bool), Failure> {
    let written = rows
        .iter()
        .map(|row| row.text(0))
        .collect::<Result<HashSet<_>, _>>()?;
    let has_today = written.contains(today);
    let days = (i64::from(!has_today)..)
        .take_while(|ago| written.contains(days_before(today, *ago).as_str()))
        .count();
    Ok((days as i64, has_today))
}

/// `before` is what to write first, in the same trip.
async fn read<D: Database>(
    caller: &Caller<'_, D>,
    today: &str,
    mut before: Vec<Statement>,
) -> Answer {
    let mut streak = (0, false);
    for days in WINDOWS {
        let mut statements = std::mem::take(&mut before);
        statements.push(select(&caller.who, &days_before(today, days), today));
        let answers = caller.run(statements).await?;
        streak = count(&answers[answers.len() - 1], today)?;
        if streak.0 < days {
            break;
        }
    }
    Ok(json!({ "days": streak.0, "today": streak.1 }))
}

/// The one that is alive on a day, which the phone says: it knows where it is.
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let day = caller.request.asked("day").filter(|day| is_day(day));
    read(caller, &day.ok_or(Failure::said(400, NOT_A_DAY))?, vec![]).await
}

/// A day without expenses also counts, when the person says it.
pub async fn mark_quiet<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let date = Fields::read(caller.request)?.date()?;
    let now = caller.who.now;
    // Only today, wherever the phone is: the days before are already what they were.
    if date < bogota_day(now, -1) || date > bogota_day(now, 1) {
        return Err(Failure::said(400, "Solo puedes marcar el día de hoy."));
    }
    let insert = mine!(
        caller.who,
        [
            "INSERT INTO quiet_days (user_id, date) SELECT user_id, ?3 FROM auth_sessions
             WHERE token = ?1 AND expires_at > ?2 ON CONFLICT DO NOTHING"
        ],
        &date
    );
    read(caller, &date, vec![insert]).await
}
