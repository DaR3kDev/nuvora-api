use std::collections::HashSet;

use serde_json::Value;

use super::domain::{Recurring, RecurringError};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, transaction::Records};
use crate::modules::accounts::open;
use crate::modules::pockets::automatic::contributions;
use crate::modules::pockets::automatic::income::{Income, share_out};
use crate::modules::transactions::{check, select_category};
use crate::modules::{Done, all, is_repeated};
use crate::shared::Failure;
use crate::shared::utils::bogota_day;

pub async fn list<D: Database>(records: &Records<'_, D>) -> Done<Value> {
    let query = store::select_all(&records.who);
    Ok(all(&records.run(vec![query]).await?[0], &store::NAMES))
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    let answers = records
        .run(vec![store::select_one(&records.who, id)])
        .await?;
    let row = answers[0].first().ok_or(RecurringError::NotFound)?;
    Ok(row.json(&store::NAMES))
}

pub async fn create<D: Database>(records: &Records<'_, D>, id: &str, rule: &Recurring) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_saved(who, id),
                    open::select(who, Some(&rule.what.account_id), None),
                    select_category(who, &rule.what),
                ])
                .await?;
            let missing = RecurringError::NotFound;
            if is_repeated(&answers[0], &store::SAVED, rule, missing)? {
                return Ok(());
            }
            rule.check_future(who.now)?;
            check(&answers[1], &answers[2], &[])?;
            change.write(store::insert(who, id, rule));
            Ok(())
        })
        .await?;
    record_due(records).await
}

pub async fn update<D: Database>(records: &Records<'_, D>, id: &str, rule: &Recurring) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_current(who, id),
                    open::select(who, Some(&rule.what.account_id), None),
                    select_category(who, &rule.what),
                ])
                .await?;
            let current = answers[0].first().ok_or(RecurringError::NotFound)?;
            let current = store::read_current(current)?;
            // In an archived account it can only stay paused.
            let kept = (!rule.active).then_some(current.account_id.as_str());
            check(&answers[1], &answers[2], kept.as_slice())?;
            let (start, next) = rule.dates_after(current, who.now)?;
            change.write(store::update(who, id, rule, &start, &next));
            Ok(())
        })
        .await?;
    record_due(records).await
}

/// What it already recorded stays.
pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    let delete = store::delete(&records.who, id);
    if records.run(vec![delete]).await?[0].is_empty() {
        return Err(RecurringError::NotFound.into());
    }
    Ok(())
}

/// What has a date and nobody records. Most of the times there is nothing to do, nor to lock.
/// Returns how many there were.
pub async fn run<D: Database>(records: &Records<'_, D>) -> Done<usize> {
    let who = &records.who;
    let mut statements = contributions::select(who).to_vec();
    statements.push(store::select_due(who, &bogota_day(who.now, 0)));
    let answers = records.run(statements).await?;
    let mut made = 0;
    if !answers[3].is_empty() {
        // First the incomes: the contributions may need that money.
        made += record(records).await?;
    }
    if made > 0 || contributions::are_due(&answers, who.now)? {
        made += contributions::make(records).await?;
    }
    Ok(made)
}

async fn record_due<D: Database>(records: &Records<'_, D>) -> Done<()> {
    let who = &records.who;
    let due = store::select_due(who, &bogota_day(who.now, 0));
    if !records.run(vec![due]).await?[0].is_empty() {
        record(records).await?;
    }
    Ok(())
}

/// Safe to call at any time: the id of each movement comes from its rule and date, and the rule
/// moves on at the same time, so one the user deletes does not come back. Everything goes in a few
/// trips, even after a year away. Returns how many there were.
async fn record<D: Database>(records: &Records<'_, D>) -> Done<usize> {
    let today = bogota_day(records.who.now, 0);
    records
        .change(async |change| {
            let who = change.who;
            // Read again: another phone could have recorded them in between.
            let answers = change.read(vec![store::select_due(who, &today)]).await?;
            let rules = store::read_rules(&answers[0])?;
            let (mut days, mut moves, mut incomes) = (vec![], vec![], vec![]);
            for rule in &rules {
                let (due, next) = rule
                    .due(&today)
                    .ok_or_else(|| Failure::Broken("A rule has a damaged date".into()))?;
                for day in due {
                    if rule.r#type == "income" {
                        incomes.push(Income {
                            id: rule.movement_id(&day),
                            account_id: rule.account_id.clone(),
                            amount: rule.amount,
                        });
                    }
                    days.push((rule.id.as_str(), day));
                }
                moves.push((rule.id.as_str(), next));
            }
            if days.is_empty() {
                return Ok(0);
            }
            change.write(store::move_on(who, &moves));
            let answers = change
                .read(vec![store::insert_movements(who, &days)])
                .await?;
            let added = answers[0]
                .iter()
                .map(|row| row.text(0))
                .collect::<Result<HashSet<_>, _>>()?;
            incomes.retain(|income| added.contains(income.id.as_str()));
            if !incomes.is_empty() {
                share_out(change, &incomes).await?;
            }
            Ok(added.len())
        })
        .await
}
