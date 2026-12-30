use serde_json::Value;

use super::domain::{Category, CategoryError};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, Row, transaction::Records};
use crate::modules::{Done, all};
use crate::shared::utils::check_same;

fn found(rows: &[Row]) -> Done<Value> {
    let row = rows.first().ok_or(CategoryError::NotFound)?;
    Ok(row.json(&store::NAMES))
}

pub async fn list<D: Database>(records: &Records<'_, D>) -> Done<Value> {
    let query = store::select_all(&records.who);
    Ok(all(&records.run(vec![query]).await?[0], &store::NAMES))
}

pub async fn get<D: Database>(records: &Records<'_, D>, id: &str) -> Done<Value> {
    found(
        &records
            .run(vec![store::select_one(&records.who, id)])
            .await?[0],
    )
}

pub async fn create<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    category: &Category,
) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::select_part(who, category.salary_part_id.as_ref()),
            store::insert(who, id, category),
            store::select_one(who, id),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(CategoryError::NoSalaryPart.into());
    }
    check_same(&found(&answers[2])?, category)
}

pub async fn update<D: Database>(
    records: &Records<'_, D>,
    id: &str,
    category: &Category,
) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::select_part(who, category.salary_part_id.as_ref()),
            store::update(who, id, category),
            store::select_one(who, id),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(CategoryError::NoSalaryPart.into());
    }
    if answers[1].is_empty() {
        found(&answers[2])?;
        return Err(CategoryError::TypeInUse.into());
    }
    Ok(())
}

pub async fn remove<D: Database>(records: &Records<'_, D>, id: &str) -> Done<()> {
    let who = &records.who;
    let answers = records
        .run(vec![
            store::delete_unused(who, id),
            store::select_one(who, id),
        ])
        .await?;
    if answers[0].is_empty() {
        found(&answers[1])?;
        return Err(CategoryError::InUse.into());
    }
    Ok(())
}
