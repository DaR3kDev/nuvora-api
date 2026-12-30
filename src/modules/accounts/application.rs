use serde_json::Value;

use super::card;
use super::domain::{Account, AccountError, Details};
use super::infrastructure as store;
use crate::infrastructure::database::transaction::Records;
use crate::infrastructure::database::{Database, Row};
use crate::modules::Done;
use crate::shared::utils::bogota_day;

fn found(rows: &[Row]) -> Done<Account> {
    Ok(store::read(rows.first().ok_or(AccountError::NotFound)?)?)
}

pub async fn list<D: Database>(records: &Records<'_, D>) -> Done<Vec<Account>> {
    let answers = records.run(vec![store::select_all(&records.who)]).await?;
    Ok(answers[0]
        .iter()
        .map(store::read)
        .collect::<Result<_, _>>()?)
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Account> {
    found(
        &records
            .run(vec![store::select_one(&records.who, id)])
            .await?[0],
    )
}

/// Gives the one that is saved with that id, which is another one if it was already there.
pub async fn create<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    details: &Details,
) -> Done<Account> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::insert(who, id, details),
            store::select_one(who, id),
        ])
        .await?;
    found(&answers[1])
}

pub async fn update<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    details: &Details,
) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::select_pockets(who, id),
            store::update(who, id, details),
        ])
        .await?;
    match (answers[1].is_empty(), answers[0].is_empty()) {
        (false, _) => Ok(()),
        (true, true) => Err(AccountError::NotFound.into()),
        (true, false) => Err(AccountError::CardWithPockets.into()),
    }
}

pub async fn set_archived<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    archived: bool,
) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::select_pending(who, id),
            store::set_archived(who, id, archived),
        ])
        .await?;
    let pending = store::read_pending(answers[0].first().ok_or(AccountError::NotFound)?)?;
    if archived {
        pending.check_archive()?;
    }
    Ok(())
}

/// What to pay of a credit card, and when. Nothing for the accounts that are not one.
pub async fn card_status<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Option<Value>> {
    let who = &records.who;
    // The last cutoff was a month ago at most. Older ones, in one payment, are all billed.
    let since = bogota_day(who.now, -62);
    let answers = records
        .run(vec![
            store::select_one(who, id),
            store::select_purchases(who, id, &since),
        ])
        .await?;
    let account = found(&answers[0])?;
    let Some((cutoff_day, payment_day)) = account.billing_days() else {
        return Ok(None);
    };
    let purchases = answers[1]
        .iter()
        .map(store::read_purchase)
        .collect::<Result<Vec<_>, _>>()?;
    let today = bogota_day(who.now, 0);
    Ok(card::status(
        cutoff_day,
        payment_day,
        account.balance,
        &purchases,
        &today,
    ))
}

pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::delete_unused(who, id),
            store::select_one(who, id),
        ])
        .await?;
    if !answers[0].is_empty() {
        return Ok(());
    }
    found(&answers[1])?;
    Err(AccountError::InUse.into())
}
