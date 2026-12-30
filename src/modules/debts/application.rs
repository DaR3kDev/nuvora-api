use serde::Serialize;
use serde_json::Value;

use super::domain::{Debt, DebtError, Owed, Payment, check_paid};
use super::infrastructure as store;
use crate::infrastructure::database::transaction::{Records, Who};
use crate::infrastructure::database::{Database, Row, Statement};
use crate::modules::accounts::open;
use crate::modules::{Done, is_repeated};

fn select_account(who: &Who, account: Option<&String>) -> Statement {
    open::select(who, account.map(String::as_str), None)
}

/// `kept` is the one it already had.
fn check_account(rows: &[Row], account: Option<&String>, kept: Option<&str>) -> Done<()> {
    open::check(rows, usize::from(account.is_some()), kept.as_slice())
}

fn found(rows: &[Row]) -> Done<Owed> {
    Ok(store::read_owed(rows.first().ok_or(DebtError::NotFound)?)?)
}

pub async fn list<D: Database>(records: &Records<'_, D>) -> Done<Value> {
    let (who, cipher) = (&records.who, records.cipher);
    let mut answers = records.run(store::select_all(who)).await?;
    let plain = store::seal_plain(who, &answers[0], cipher)?;
    if !plain.is_empty() {
        records.run(plain).await?;
    }
    cipher.open_rows(&mut answers[0], &store::SEALED)?;
    Ok(store::read_all(&answers[0], &answers[1])?)
}

pub async fn create<D: Database>(records: &Records<'_, D>, id: &str, debt: &Debt) -> Done<()> {
    let (account, cipher) = (debt.account_id.as_ref(), records.cipher);
    records
        .change(async |change| {
            let who = change.who;
            let mut answers = change
                .read(vec![
                    store::select_saved(who, id),
                    select_account(who, account),
                ])
                .await?;
            cipher.open_rows(&mut answers[0], &store::SAVED_SEALED)?;
            if is_repeated(&answers[0], &store::SAVED, debt, DebtError::NotFound)? {
                return Ok(());
            }
            check_account(&answers[1], account, None)?;
            change.write(store::insert(who, id, debt, cipher)?);
            Ok(())
        })
        .await
}

pub async fn update<D: Database>(records: &Records<'_, D>, id: &str, debt: &Debt) -> Done<()> {
    let account = debt.account_id.as_ref();
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_owed(who, id),
                    select_account(who, account),
                ])
                .await?;
            let current = found(&answers[0])?;
            check_account(&answers[1], account, current.account_id.as_deref())?;
            check_paid(debt.amount, current.paid)?;
            change.write(store::update(who, id, debt, records.cipher)?);
            Ok(())
        })
        .await
}

/// With its payments: the accounts go back to how they were without it.
pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    let answers = records.run(store::delete(&records.who, id)).await?;
    if answers[1].is_empty() {
        return Err(DebtError::NotFound.into());
    }
    Ok(())
}

pub async fn add_payment<D: Database>(
    records: &Records<'_, D>,
    debt_id: &str,
    id: &str,
    payment: &Payment,
) -> Done<()> {
    /// The same one in another debt is not a repeated request.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Whole<'a> {
        debt_id: &'a str,
        #[serde(flatten)]
        payment: &'a Payment,
    }
    let whole = Whole { debt_id, payment };
    let account = payment.account_id.as_ref();
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_owed(who, debt_id),
                    store::select_saved_payment(who, id),
                    select_account(who, account),
                ])
                .await?;
            let debt = found(&answers[0])?;
            let missing = DebtError::PaymentNotFound;
            if is_repeated(&answers[1], &store::SAVED_PAYMENT, &whole, missing)? {
                return Ok(());
            }
            check_account(&answers[2], account, None)?;
            check_paid(debt.amount, debt.paid + payment.amount)?;
            change.write(store::insert_payment(who, debt_id, id, payment));
            Ok(())
        })
        .await
}

pub async fn update_payment<D: Database>(
    records: &Records<'_, D>,
    debt_id: &str,
    id: &str,
    payment: &Payment,
) -> Done<()> {
    let account = payment.account_id.as_ref();
    records
        .change(async |change| {
            let who = change.who;
            let answers = change
                .read(vec![
                    store::select_payment(who, debt_id, id),
                    store::select_owed(who, debt_id),
                    select_account(who, account),
                ])
                .await?;
            let current = answers[0].first().ok_or(DebtError::PaymentNotFound)?;
            let current = store::read_payment(current)?;
            let debt = found(&answers[1])?;
            check_account(&answers[2], account, current.account_id.as_deref())?;
            let others = debt.paid - current.amount;
            check_paid(debt.amount, others + payment.amount)?;
            change.write(store::update_payment(who, id, payment));
            Ok(())
        })
        .await
}

pub async fn remove_payment<D: Database>(
    records: &Records<'_, D>,
    debt_id: &str,
    id: &str,
) -> Done<()> {
    let delete = store::delete_payment(&records.who, debt_id, id);
    if records.run(vec![delete]).await?[0].is_empty() {
        return Err(DebtError::PaymentNotFound.into());
    }
    Ok(())
}
