use serde_json::Value;

use super::domain::{Movement, Pocket, PocketError, check_percent, is_open};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, transaction::Records};
use crate::modules::accounts::open;
use crate::modules::{Done, all, is_repeated};

pub async fn list<D: Database>(records: &Records<'_, D>) -> Done<Value> {
    let (who, cipher) = (&records.who, records.cipher);
    let mut answers = records.run(vec![store::select_all(who)]).await?;
    let plain = store::seal_descriptions(who, &answers[0], cipher)?;
    if !plain.is_empty() {
        records.run(plain).await?;
    }
    cipher.open_rows(&mut answers[0], &store::SEALED)?;
    Ok(all(&answers[0], &store::NAMES))
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    let mut answers = records
        .run(vec![store::select_one(&records.who, id)])
        .await?;
    records.cipher.open_rows(&mut answers[0], &store::SEALED)?;
    let row = answers[0].first().ok_or(PocketError::NotFound)?;
    Ok(row.json(&store::NAMES))
}

pub async fn create<D: Database>(records: &Records<'_, D>, id: &str, pocket: &Pocket) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let mut answers = change
                .read(vec![
                    store::select_saved(who, id),
                    open::select(who, Some(&pocket.account_id), None),
                    store::select_percents(who, id, Some(&pocket.account_id)),
                ])
                .await?;
            records
                .cipher
                .open_rows(&mut answers[0], &store::SAVED_SEALED)?;
            if is_repeated(&answers[0], &store::SAVED, pocket, PocketError::NotFound)? {
                return Ok(());
            }
            open::check(&answers[1], 1, &[])?;
            if answers[1][0].text(3)? == "card" {
                return Err(PocketError::OnCard.into());
            }
            check_percent(&store::read_percents(&answers[2])?, pocket.income_percent)?;
            change.write(store::insert(who, id, pocket, records.cipher)?);
            Ok(())
        })
        .await
}

pub async fn update<D: Database>(records: &Records<'_, D>, id: &str, pocket: &Pocket) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_current(who, id),
                    store::select_percents(who, id, None),
                ])
                .await?;
            let current = store::read_current(answers[0].first().ok_or(PocketError::NotFound)?)?;
            if current.account_id != pocket.account_id {
                return Err(PocketError::AnotherAccount.into());
            }
            if is_open(&current.status) {
                check_percent(&store::read_percents(&answers[1])?, pocket.income_percent)?;
            }
            change.write(store::update(who, id, pocket, records.cipher)?);
            Ok(())
        })
        .await
}

pub async fn set_status<D: Database>(records: &Records<'_, D>, id: &str, status: &str) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_current(who, id),
                    store::select_account(who, id),
                    store::select_percents(who, id, None),
                ])
                .await?;
            let current = store::read_current(answers[0].first().ok_or(PocketError::NotFound)?)?;
            if current.status == status {
                return Ok(());
            }
            current.check_status(status)?;
            if is_open(status) {
                open::check(&answers[1], 1, &[])?;
                check_percent(&store::read_percents(&answers[2])?, current.income_percent)?;
            }
            change.write(store::set_status(who, id, status));
            Ok(())
        })
        .await
}

/// One that has held money keeps its history: it can only be archived.
pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    let who = &records.who;
    let [leave_plan, delete] = store::delete_unused(who, id);
    let answers = records
        .run(vec![leave_plan, delete, store::select_exists(who, id)])
        .await?;
    match (answers[1].is_empty(), answers[2].is_empty()) {
        (false, _) => Ok(()),
        (true, true) => Err(PocketError::NotFound.into()),
        (true, false) => Err(PocketError::HasHistory.into()),
    }
}

pub async fn movements<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    let (who, cipher) = (&records.who, records.cipher);
    let mut answers = records
        .run(vec![
            store::select_exists(who, id),
            store::select_movements(who, id),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(PocketError::NotFound.into());
    }
    let plain = store::seal_notes(who, &answers[1], cipher)?;
    if !plain.is_empty() {
        records.run(plain).await?;
    }
    cipher.open_rows(&mut answers[1], &store::MOVEMENT_SEALED)?;
    Ok(all(&answers[1], &store::MOVEMENT_NAMES))
}

/// Contributes, withdraws or transfers.
pub async fn move_money<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    movement: &Movement,
) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            let mut answers = change
                .read(vec![
                    store::select_saved_movement(who, id),
                    store::select_funds(who, movement.from_pocket_id.as_ref()),
                    store::select_funds(who, movement.to_pocket_id.as_ref()),
                ])
                .await?;
            records
                .cipher
                .open_rows(&mut answers[0], &store::SAVED_MOVEMENT_SEALED)?;
            let missing = PocketError::NotFound;
            if is_repeated(&answers[0], &store::SAVED_MOVEMENT, movement, missing)? {
                return Ok(());
            }
            let from = store::read_funds(&answers[1])?;
            let to = store::read_funds(&answers[2])?;
            movement.check(from.as_ref(), to.as_ref())?;
            change.write(store::insert_movement(who, id, movement, records.cipher)?);
            Ok(())
        })
        .await
}
