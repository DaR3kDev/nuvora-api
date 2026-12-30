//! Money set aside inside an account.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "pockets")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub user_id: String,
    pub account_id: String,
    pub name: String,
    pub description: String,
    pub goal_amount: Option<i64>,
    pub deadline: Option<String>,
    pub status: String,
    pub auto_amount: Option<i64>,
    pub auto_day: Option<i64>,
    pub auto_since: Option<String>,
    pub income_percent: f64,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::accounts::Entity",
        from = "Column::AccountId",
        to = "super::accounts::Column::Id"
    )]
    Account,
}

impl ActiveModelBehavior for ActiveModel {}
