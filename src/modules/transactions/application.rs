use serde_json::{Value, json};
use validator::ValidateLength;

use super::domain::{
    ImportRow, Imported, MAX_ROWS, Transaction, TransactionError, What, check_undo,
};
use super::infrastructure::{self as store, Own};
use super::search::Search;
use crate::infrastructure::database::transaction::{Records, Who};
use crate::infrastructure::database::{Database, Row, Statement};
use crate::modules::accounts::open;
use crate::modules::pockets::automatic::income::{Income, share_out, take_back, take_back_all};
use crate::modules::{Done, all, is_repeated, transfers};
use crate::shared::types::month::Month;

/// Rows that a search shows.
const MAX_FOUND: usize = 100;

/// `kept` are the accounts it already had.
pub fn check(accounts: &[Row], category: &[Row], kept: &[&str]) -> Done<()> {
    open::check(accounts, 1, kept)?;
    if category.is_empty() {
        return Err(TransactionError::WrongCategory.into());
    }
    Ok(())
}

fn income(id: &str, what: &What) -> [Income; 1] {
    [Income {
        id: id.into(),
        account_id: what.account_id.clone(),
        amount: what.amount,
    }]
}

pub async fn list<D: Database>(records: &Records<'_, D>, month: Month) -> Done<Value> {
    let query = store::select_all(&records.who, &month.range());
    Ok(all(&records.run(vec![query]).await?[0], &store::NAMES))
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    let answers = records
        .run(vec![store::select_one(&records.who, id)])
        .await?;
    let row = answers[0].first().ok_or(TransactionError::NotFound)?;
    Ok(row.json(&store::NAMES))
}

/// In every month, with the transfers.
pub async fn search<D: Database>(records: &Records<'_, D>, search: &Search) -> Done<Value> {
    let who = &records.who;
    let mut statements = vec![store::search(who, search, MAX_FOUND)];
    if matches!(search.kind, None | Some("transfer")) {
        statements.push(transfers::search(who, search, MAX_FOUND));
    }
    let answers = records.run(statements).await?;
    let [count, income, expense] = store::read_totals(&answers[0])?;
    let transfers = answers.get(1).map(Vec::as_slice).unwrap_or_default();
    Ok(json!({
        "transactions": all(&answers[0], &store::NAMES), "count": count, "income": income, "expense": expense,
        "transfers": all(transfers, &transfers::NAMES),
    }))
}

/// What there is to look at before saving one.
fn select_before(who: &Who, id: &str, what: &What) -> Vec<Statement> {
    vec![
        store::select_saved(who, id),
        open::select(who, Some(&what.account_id), None),
        store::select_category(who, what),
    ]
}

/// An income is shared out among the pockets that ask for a part.
pub async fn create<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    transaction: &Transaction,
) -> Done<()> {
    let what = &transaction.what;
    records
        .change(async |change| {
            let who = change.who;
            let answers = change.read(select_before(who, id, what)).await?;
            let missing = TransactionError::NotFound;
            if is_repeated(&answers[0], &store::SAVED, transaction, missing)? {
                return Ok(());
            }
            check(&answers[1], &answers[2], &[])?;
            change.write(store::insert(who, id, transaction));
            if what.is_income() {
                share_out(change, &income(id, what)).await?;
            }
            Ok(())
        })
        .await
}

pub async fn update<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    transaction: &Transaction,
) -> Done<()> {
    let what = &transaction.what;
    records
        .change(async |change| {
            let who = change.who;
            let answers = change.read(select_before(who, id, what)).await?;
            let current = store::read_effect(&answers[0])?.ok_or(TransactionError::NotFound)?;
            check(&answers[1], &answers[2], &[&current.account_id])?;
            change.write(store::update(who, id, transaction));
            if current.is_the_same(what) {
                return Ok(());
            }
            // Incomes that were never shared out stay that way when they are corrected. An expense
            // was not an income until now, so it is shared out like a new one.
            let was_shared = take_back(change, id).await?;
            if what.is_income() && (was_shared || current.is_expense()) {
                share_out(change, &income(id, what)).await?;
            }
            Ok(())
        })
        .await
}

pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    records
        .change(async |change| {
            let delete = store::delete(change.who, id);
            if change.read(vec![delete]).await?[0].is_empty() {
                return Err(TransactionError::NotFound.into());
            }
            take_back(change, id).await?;
            Ok(())
        })
        .await
}

/// Adds movements that already happened, and gives the ids of the new ones. Incomes are not shared
/// out among the pockets: that money was spent or saved long ago.
pub async fn import<D: Database>(
    records: &Records<'_, D>,
    rows: Vec<ImportRow>,
) -> Done<Vec<String>> {
    if !rows.validate_length(None, Some(MAX_ROWS), None) {
        return Err(TransactionError::TooManyRows.into());
    }
    let added = records
        .change(async |change| {
            let who = change.who;
            let answers = change.read(store::select_own(who)).await?;
            let own = Own::read(&answers)?;
            if !rows.iter().all(|row| own.has(&row.what)) {
                return Err(TransactionError::NotAvailable.into());
            }
            let movements: Vec<_> = rows
                .into_iter()
                .map(|row| Imported::new(own.user, row))
                .collect();
            let insert = store::insert_imported(who, &movements);
            Ok(change.read(vec![insert]).await?.remove(0))
        })
        .await?;
    let ids = added.iter().map(|row| Ok(row.text(0)?.into()));
    ids.collect()
}

/// Takes back the ones that an import just added.
pub async fn undo_import<D: Database>(records: &Records<'_, D>, ids: &[String]) -> Done<()> {
    check_undo(ids)?;
    records
        .change(async |change| {
            let delete = store::delete_all(change.who, ids);
            change.read(vec![delete]).await?;
            // One could have been edited later into an income.
            take_back_all(change, ids).await
        })
        .await
}
