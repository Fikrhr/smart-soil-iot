use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "readings")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub device_id: String,
    #[sea_orm(primary_key, auto_increment = false)]
    pub ts_ms: i64,
    pub plot_id: String,
    pub moisture: f64,
    pub temperature: f64,
    pub ph: f64,
    pub ec: f64,
    pub quality: String,
    pub npk_pct: f64,
    pub npk_category: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
