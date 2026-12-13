use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "plant_profiles")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub plant_id: String,
    pub display_name: String,
    pub applicable_stages_json: String,
    pub notes: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
