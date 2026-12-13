//! M3 - Soil Data Platform and Visualization.
//!
//! Penyimpanan berbasis ORM SeaORM (PostgreSQL / Supabase & SQLite in-memory),
//! REST API (Axum), agregasi time-series, filter alert, metadata perangkat, dan dashboard web.

pub mod aggregate;
pub mod alerts;
pub mod api;
pub mod devices;
pub mod entity;
pub mod orm_store;
pub mod overview;
pub mod plots;
pub mod store;

pub use orm_store::OrmPlatform;
pub use store::SqlitePlatform;
