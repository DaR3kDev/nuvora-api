use serde_json::Value;

use super::domain::BudgetError;
use super::infrastructure as store;
use crate::infrastructure::database::{Database, transaction::Records};
use crate::modules::{Done, all};
use crate::shared::types::month::Month;

pub async fn list<D: Database>(records: &Records<'_, D>, month: Month) -> Done<Value> {
    let query = store::select_all(&records.who, &month.range());
    Ok(all(&records.run(vec![query]).await?[0], &store::NAMES))
}

/// Without a limit there is no budget, but the category and its expenses stay.
pub async fn set_limit<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    limit: Option<i64>,
) -> Done<()> {
    let update = store::set_limit(&records.who, id, limit);
    if records.run(vec![update]).await?[0].is_empty() {
        return Err(BudgetError::NotFound.into());
    }
    Ok(())
}
