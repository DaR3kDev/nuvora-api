use super::domain::{Streak, WINDOWS, check_today};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, Statement, transaction::Records};
use crate::modules::Done;
use crate::shared::utils::days_before;

/// `before` is what to write first, in the same trip.
async fn read<D: Database>(
    records: &Records<'_, D>,
    today: &str,
    mut before: Vec<Statement>,
) -> Done<Streak> {
    let mut streak = Streak::default();
    for days in WINDOWS {
        let mut statements = std::mem::take(&mut before);
        let since = days_before(today, days);
        statements.push(store::select_days(&records.who, &since, today));
        let days_written = records.run(statements).await?.pop().unwrap_or_default();
        let written = days_written
            .iter()
            .map(|row| row.text(0))
            .collect::<Result<_, _>>()?;
        streak = Streak::count(&written, today);
        if streak.days < days {
            break;
        }
    }
    Ok(streak)
}

pub async fn get<D: Database>(records: &Records<'_, D>, today: &str) -> Done<Streak> {
    read(records, today, vec![]).await
}

/// A day without expenses also counts, when the person says it.
pub async fn mark_quiet<D: Database>(records: &Records<'_, D>, date: &str) -> Done<Streak> {
    check_today(date, records.who.now)?;
    let insert = store::insert_quiet(&records.who, date);
    read(records, date, vec![insert]).await
}
