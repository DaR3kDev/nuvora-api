//! Where the money is: cash, a bank, savings or a card.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "accounts")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub initial_balance: i64,
    pub user_id: Option<String>,
    pub archived: bool,
    pub credit_limit: Option<i64>,
    pub cutoff_day: Option<i64>,
    pub payment_day: Option<i64>,
}

#[derive(Clone, Copy, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
