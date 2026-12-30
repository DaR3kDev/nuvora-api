//! The part of each income that goes to the pockets.

pub use super::domain::Income;
use super::domain::shares_of;
use super::infrastructure as store;
use crate::infrastructure::database::{Database, transaction::Change};
use crate::modules::Done;

/// The incomes were already written.
pub async fn share_out<D: Database>(change: &mut Change<'_, D>, incomes: &[Income]) -> Done<()> {
    let who = change.who;
    let answers = change.read(store::select_asking(who, incomes)).await?;
    let shares = shares_of(
        incomes,
        store::read_numbers(&answers[0])?,
        store::read_asking(&answers[1])?,
        &store::read_numbers(&answers[2])?,
    );
    if !shares.is_empty() {
        change.write(store::insert_shares(who, &shares));
    }
    Ok(())
}

/// `take_back`, for many. Most of them were never shared out.
pub async fn take_back_all<D: Database>(change: &mut Change<'_, D>, ids: &[String]) -> Done<()> {
    let shared = store::select_shared(change.who, ids);
    let answers = change.read(vec![shared]).await?;
    for id in store::read_ids::<Vec<_>>(&answers[0])? {
        take_back(change, &id).await?;
    }
    Ok(())
}

/// Takes back what an income put in pockets, because it was edited or deleted. Returns whether the
/// income was ever shared out.
pub async fn take_back<D: Database>(change: &mut Change<'_, D>, income_id: &str) -> Done<bool> {
    let who = change.who;
    let answers = change.read(store::select_given(who, income_id)).await?;
    let count = answers[0][0].integer(0)?;
    for pocket in store::read_given(&answers[1])? {
        let amount = pocket.to_take();
        if amount > 0 {
            let id = &pocket.pocket_id;
            change.write(store::insert_reversal(who, income_id, id, amount, count));
        }
    }
    Ok(count > 0)
}
