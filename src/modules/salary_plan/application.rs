use super::domain::{Plan, PlanError};
use super::infrastructure as store;
use super::month::MonthOfPlan;
use crate::infrastructure::database::{Database, transaction::Records};
use crate::modules::Done;
use crate::shared::types::month::Month;

/// The plan and how each part is doing.
pub async fn get<D: Database>(records: &Records<'_, D>, month: Month) -> Done<MonthOfPlan> {
    let answers = records
        .run(store::select_month(&records.who, &month.range()))
        .await?;
    Ok(MonthOfPlan::new(store::read_month(&answers)?))
}

pub async fn save<D: Database>(records: &Records<'_, D>, plan: &Plan) -> Done<()> {
    records
        .change(async |change| {
            let who = change.who;
            // The ones of other users are missing.
            let answers = change.read(store::select_used(who, plan)).await?;
            if answers[0].len() < plan.categories().len() {
                return Err(PlanError::NoCategory.into());
            }
            if answers[1].len() < plan.pockets().len() {
                return Err(PlanError::NoPocket.into());
            }
            if !answers[2].is_empty() {
                return Err(PlanError::PartOfAnother.into());
            }
            for statement in store::replace(who, plan) {
                change.write(statement);
            }
            Ok(())
        })
        .await
}

pub async fn remove<D: Database>(records: &Records<'_, D>) -> Done<()> {
    records.run(store::delete(&records.who)).await?;
    Ok(())
}
