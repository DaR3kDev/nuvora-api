use serde_json::Value;

use super::domain::{Transfer, TransferError, check_pockets};
use super::infrastructure as store;
use crate::infrastructure::database::transaction::{Records, Who};
use crate::infrastructure::database::{Database, Statement};
use crate::modules::accounts::open;
use crate::modules::{Done, all, is_repeated};
use crate::shared::types::month::Month;

/// What there is to look at before saving one.
fn select_before(who: &Who, id: &str, transfer: &Transfer) -> Vec<Statement> {
    let (from, to) = (&transfer.from_account_id, &transfer.to_account_id);
    vec![
        store::select_saved(who, id),
        open::select(who, Some(from), Some(to)),
        store::select_funds(who, Some(from), id),
    ]
}

pub async fn list<D: Database>(records: &Records<'_, D>, month: Month) -> Done<Value> {
    let query = store::select_all(&records.who, &month.range());
    Ok(all(&records.run(vec![query]).await?[0], &store::NAMES))
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    let answers = records
        .run(vec![store::select_one(&records.who, id)])
        .await?;
    let row = answers[0].first().ok_or(TransferError::NotFound)?;
    Ok(row.json(&store::NAMES))
}

pub async fn create<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    transfer: &Transfer,
) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change.read(select_before(who, id, transfer)).await?;
            let missing = TransferError::NotFound;
            if is_repeated(&answers[0], &store::SAVED, transfer, missing)? {
                return Ok(());
            }
            open::check(&answers[1], 2, &[])?;
            check_pockets(&store::read_funds(&answers[2])?, |account| {
                transfer.money().effect(account)
            })?;
            change.write(store::insert(who, id, transfer));
            Ok(())
        })
        .await
}

pub async fn update<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    transfer: &Transfer,
) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change.read(select_before(who, id, transfer)).await?;
            let old = store::read_moved(&answers[0])?.ok_or(TransferError::NotFound)?;
            open::check(&answers[1], 2, &[old.from, old.to])?;
            check_pockets(&store::read_funds(&answers[2])?, |account| {
                transfer.money().effect(account) - old.effect(account)
            })?;
            change.write(store::update(who, id, transfer));
            Ok(())
        })
        .await
}

pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_saved(who, id),
                    store::select_funds(who, None, id),
                ])
                .await?;
            let old = store::read_moved(&answers[0])?.ok_or(TransferError::NotFound)?;
            check_pockets(&store::read_funds(&answers[1])?, |account| {
                -old.effect(account)
            })?;
            change.write(store::delete(who, id));
            Ok(())
        })
        .await
}
