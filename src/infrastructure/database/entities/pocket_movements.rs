//! What goes in and out of the pockets.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "pocket_movements")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub user_id: String,
    pub r#type: String,
    pub origin: String,
    pub amount: i64,
    pub from_pocket_id: Option<String>,
    pub to_pocket_id: Option<String>,
    pub source_transaction_id: Option<String>,
    pub note: String,
    pub date: String,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::pockets::Entity",
        from = "Column::FromPocketId",
        to = "super::pockets::Column::Id"
    )]
    From,
    #[sea_orm(
        belongs_to = "super::pockets::Entity",
        from = "Column::ToPocketId",
        to = "super::pockets::Column::Id"
    )]
    To,
}

impl ActiveModelBehavior for ActiveModel {}
