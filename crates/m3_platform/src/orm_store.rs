use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveValue::NotSet, ColumnTrait, ConnectOptions, ConnectionTrait, Database,
    DatabaseConnection, DbErr, EntityTrait, QueryFilter, QueryOrder, Schema, Set,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use soil_contracts::reading::NutrientCategory;
use soil_contracts::{
    Alert, AlertLevel, AlertSink, ContractError, DeviceId, GrowthStage, PlantCatalog, PlantId,
    PlantProfile, PlotId, Priority, Provenance, QualityFlag, ReadingSink, ReadingSource,
    ReadingWindow, Result, RiskKind, RiskLevel, RuleCondition, RuleRepository, SoilReading,
    TreatmentRule, UserId,
};

use crate::aggregate::{validate_integrity, validate_reading};
use crate::devices::DeviceMeta;
use crate::entity::{
    alert, device, plant_profile, plot, plot_alias, plot_plant, reading, treatment_rule,
};
use crate::plots::PlotMeta;

const MAX_ALERT_MESSAGE_CHARS: usize = 500;

fn db_err(error: DbErr) -> ContractError {
    ContractError::Storage(error.to_string())
}

fn quality_text(quality: QualityFlag) -> &'static str {
    match quality {
        QualityFlag::Good => "good",
        QualityFlag::Suspect => "suspect",
        QualityFlag::Bad => "bad",
        QualityFlag::Calibrating => "calibrating",
    }
}

fn quality_from_text(text: &str) -> Result<QualityFlag> {
    match text {
        "good" => Ok(QualityFlag::Good),
        "suspect" => Ok(QualityFlag::Suspect),
        "bad" => Ok(QualityFlag::Bad),
        "calibrating" => Ok(QualityFlag::Calibrating),
        _ => Err(ContractError::Storage(
            "status kualitas tidak dikenal".into(),
        )),
    }
}

fn nutrient_text(category: NutrientCategory) -> &'static str {
    match category {
        NutrientCategory::TooLittle => "too_little",
        NutrientCategory::Ideal => "ideal",
        NutrientCategory::TooMuch => "too_much",
    }
}

fn nutrient_from_text(text: &str) -> Result<NutrientCategory> {
    match text {
        "too_little" => Ok(NutrientCategory::TooLittle),
        "ideal" => Ok(NutrientCategory::Ideal),
        "too_much" => Ok(NutrientCategory::TooMuch),
        _ => Err(ContractError::Storage("kategori NPK tidak dikenal".into())),
    }
}

fn level_text(level: AlertLevel) -> &'static str {
    match level {
        AlertLevel::Info => "info",
        AlertLevel::Warning => "warning",
        AlertLevel::Critical => "critical",
    }
}

fn level_from_text(text: &str) -> Result<AlertLevel> {
    match text {
        "info" => Ok(AlertLevel::Info),
        "warning" => Ok(AlertLevel::Warning),
        "critical" => Ok(AlertLevel::Critical),
        _ => Err(ContractError::Storage("level alert tidak dikenal".into())),
    }
}

fn parse_uuid(text: &str) -> Result<uuid::Uuid> {
    uuid::Uuid::parse_str(text).map_err(|_| ContractError::Storage("uuid tidak valid".into()))
}

fn parse_time(ms: i64) -> Result<DateTime<Utc>> {
    Utc.timestamp_millis_opt(ms)
        .single()
        .ok_or_else(|| ContractError::Storage("waktu tidak valid".into()))
}

fn reading_from_model(m: reading::Model) -> Result<SoilReading> {
    Ok(SoilReading {
        device_id: DeviceId(parse_uuid(&m.device_id)?),
        plot_id: PlotId(parse_uuid(&m.plot_id)?),
        ts: parse_time(m.ts_ms)?,
        moisture_pct: m.moisture as f32,
        temperature_c: m.temperature as f32,
        npk_pct: m.npk_pct as f32,
        npk_category: nutrient_from_text(&m.npk_category)?,
        ph: m.ph as f32,
        ec_ms_cm: m.ec as f32,
        quality: quality_from_text(&m.quality)?,
    })
}

fn alert_from_model(m: alert::Model) -> Result<Alert> {
    Ok(Alert {
        plot_id: PlotId(parse_uuid(&m.plot_id)?),
        ts: parse_time(m.ts_ms)?,
        level: level_from_text(&m.level)?,
        message: m.message,
        provenance: serde_json::from_str::<Provenance>(&m.provenance)
            .map_err(|_| ContractError::Storage("provenance rusak".into()))?,
    })
}

fn plot_from_model(m: plot::Model) -> Result<PlotMeta> {
    Ok(PlotMeta {
        plot_id: PlotId(parse_uuid(&m.plot_id)?),
        name: m.name,
        area_ha: m.area_ha,
        plant: m.plant,
    })
}

fn device_from_model(m: device::Model) -> Result<DeviceMeta> {
    let plot_id = m
        .plot_id
        .as_deref()
        .map(parse_uuid)
        .transpose()?
        .map(PlotId);
    Ok(DeviceMeta {
        device_id: DeviceId(parse_uuid(&m.device_id)?),
        external_id: m.external_id,
        name: m.name,
        region: m.region,
        plot_id,
        plant: m.plant,
    })
}

async fn create_table<E: EntityTrait>(db: &DatabaseConnection, entity: E) -> Result<()> {
    let backend = db.get_database_backend();
    let schema = Schema::new(backend);
    let mut stmt = schema.create_table_from_entity(entity);
    stmt.if_not_exists();
    db.execute(backend.build(&stmt)).await.map_err(db_err)?;
    Ok(())
}

/// Penyimpanan M3 berbasis ORM (SeaORM) untuk PostgreSQL / Supabase dan SQLite in-memory.
#[derive(Clone)]
pub struct OrmPlatform {
    db: DatabaseConnection,
}

impl OrmPlatform {
    /// Membuka koneksi ke PostgreSQL (mis. `postgres://postgres:pass@localhost:5432/smart_soil`)
    /// atau SQLite (`sqlite::memory:`), lalu menyiapkan tabel otomatis lewat ORM Schema.
    pub async fn connect(database_url: &str) -> Result<Self> {
        let mut options = ConnectOptions::new(database_url.to_owned());
        options
            .max_connections(2)
            .min_connections(0)
            .idle_timeout(std::time::Duration::from_secs(20))
            .connect_timeout(std::time::Duration::from_secs(10))
            .acquire_timeout(std::time::Duration::from_secs(15));
        Self::connect_with_options(options).await
    }

    async fn connect_with_options(options: ConnectOptions) -> Result<Self> {
        let db = Database::connect(options).await.map_err(db_err)?;
        let platform = Self { db };
        platform.ensure_schema().await?;
        Ok(platform)
    }

    /// Database sementara di RAM (SQLite in-memory lewat SeaORM), khusus untuk tes dan demo offline.
    /// Pool dikunci 1 koneksi berumur panjang agar tabel :memory: tidak terhapus saat pool recycle.
    pub async fn open_in_memory() -> Result<Self> {
        let never_recycle = std::time::Duration::from_secs(365 * 24 * 3600);
        let mut options = ConnectOptions::new("sqlite::memory:".to_owned());
        options
            .max_connections(1)
            .min_connections(1)
            .max_lifetime(never_recycle)
            .idle_timeout(never_recycle);
        Self::connect_with_options(options).await
    }

    async fn ensure_schema(&self) -> Result<()> {
        create_table(&self.db, reading::Entity).await?;
        create_table(&self.db, alert::Entity).await?;
        create_table(&self.db, plot::Entity).await?;
        create_table(&self.db, device::Entity).await?;
        create_table(&self.db, plot_alias::Entity).await?;
        create_table(&self.db, plant_profile::Entity).await?;
        create_table(&self.db, plot_plant::Entity).await?;
        create_table(&self.db, treatment_rule::Entity).await?;
        Ok(())
    }

    /// Simpan satu pembacaan setelah divalidasi. `Ok(false)` berarti duplikat (device + waktu sama).
    pub async fn ingest_checked(&self, r: SoilReading) -> Result<bool> {
        validate_reading(&r)?;
        validate_integrity(&r, Utc::now())?;

        let model = reading::ActiveModel {
            device_id: Set(r.device_id.to_string()),
            ts_ms: Set(r.ts.timestamp_millis()),
            plot_id: Set(r.plot_id.to_string()),
            moisture: Set(f64::from(r.moisture_pct)),
            temperature: Set(f64::from(r.temperature_c)),
            ph: Set(f64::from(r.ph)),
            ec: Set(f64::from(r.ec_ms_cm)),
            quality: Set(quality_text(r.quality).to_string()),
            npk_pct: Set(f64::from(r.npk_pct)),
            npk_category: Set(nutrient_text(r.npk_category).to_string()),
        };

        let res = reading::Entity::insert(model)
            .on_conflict(
                OnConflict::columns([reading::Column::DeviceId, reading::Column::TsMs])
                    .do_nothing()
                    .to_owned(),
            )
            .exec(&self.db)
            .await;

        match res {
            Ok(_) => Ok(true),
            Err(DbErr::RecordNotInserted) => Ok(false),
            Err(err) => Err(db_err(err)),
        }
    }

    /// Simpan banyak pembacaan sekaligus (per batch 200) setelah divalidasi; duplikat dilewati.
    pub async fn ingest_many_checked(&self, readings: Vec<SoilReading>) -> Result<usize> {
        if readings.is_empty() {
            return Ok(0);
        }
        let now = Utc::now();
        let models = readings
            .into_iter()
            .map(|r| {
                validate_reading(&r)?;
                validate_integrity(&r, now)?;
                Ok(reading::ActiveModel {
                    device_id: Set(r.device_id.to_string()),
                    ts_ms: Set(r.ts.timestamp_millis()),
                    plot_id: Set(r.plot_id.to_string()),
                    moisture: Set(f64::from(r.moisture_pct)),
                    temperature: Set(f64::from(r.temperature_c)),
                    ph: Set(f64::from(r.ph)),
                    ec: Set(f64::from(r.ec_ms_cm)),
                    quality: Set(quality_text(r.quality).to_string()),
                    npk_pct: Set(f64::from(r.npk_pct)),
                    npk_category: Set(nutrient_text(r.npk_category).to_string()),
                })
            })
            .collect::<Result<Vec<_>>>()?;

        let total = models.len();
        for chunk in models.chunks(200) {
            let res = reading::Entity::insert_many(chunk.to_vec())
                .on_conflict(
                    OnConflict::columns([reading::Column::DeviceId, reading::Column::TsMs])
                        .do_nothing()
                        .to_owned(),
                )
                .exec(&self.db)
                .await;
            match res {
                Ok(_) | Err(DbErr::RecordNotInserted) => {}
                Err(err) => return Err(db_err(err)),
            }
        }
        Ok(total)
    }

    pub async fn register_plot(&self, meta: PlotMeta) -> Result<()> {
        let model = plot::ActiveModel {
            plot_id: Set(meta.plot_id.to_string()),
            name: Set(meta.name),
            area_ha: Set(meta.area_ha),
            plant: Set(meta.plant),
        };

        plot::Entity::insert(model)
            .on_conflict(
                OnConflict::column(plot::Column::PlotId)
                    .update_columns([
                        plot::Column::Name,
                        plot::Column::AreaHa,
                        plot::Column::Plant,
                    ])
                    .to_owned(),
            )
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn list_plots(&self) -> Result<Vec<PlotMeta>> {
        plot::Entity::find()
            .order_by_asc(plot::Column::Name)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(plot_from_model)
            .collect()
    }

    pub async fn plot_by_alias(&self, external_id: &str) -> Result<Option<PlotId>> {
        plot_alias::Entity::find_by_id(external_id.to_string())
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(|m| parse_uuid(&m.plot_id).map(PlotId))
            .transpose()
    }

    pub async fn register_plot_alias(&self, external_id: &str, plot_id: &PlotId) -> Result<()> {
        let model = plot_alias::ActiveModel {
            external_id: Set(external_id.to_string()),
            plot_id: Set(plot_id.to_string()),
        };

        plot_alias::Entity::insert(model)
            .on_conflict(
                OnConflict::column(plot_alias::Column::ExternalId)
                    .update_column(plot_alias::Column::PlotId)
                    .to_owned(),
            )
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn register_device(&self, meta: DeviceMeta) -> Result<()> {
        let model = device::ActiveModel {
            device_id: Set(meta.device_id.to_string()),
            external_id: Set(meta.external_id),
            name: Set(meta.name),
            region: Set(meta.region),
            plot_id: Set(meta.plot_id.map(|p| p.to_string())),
            plant: Set(meta.plant),
        };

        let res = device::Entity::insert(model)
            .on_conflict(
                OnConflict::column(device::Column::DeviceId)
                    .update_columns([
                        device::Column::ExternalId,
                        device::Column::Name,
                        device::Column::Region,
                        device::Column::PlotId,
                        device::Column::Plant,
                    ])
                    .to_owned(),
            )
            .exec(&self.db)
            .await;

        match res {
            Ok(_) => Ok(()),
            Err(err) => {
                let msg = err.to_string().to_lowercase();
                if msg.contains("unique") || msg.contains("duplicate key") {
                    Err(ContractError::Validation(
                        "id eksternal perangkat sudah dipakai".into(),
                    ))
                } else {
                    Err(db_err(err))
                }
            }
        }
    }

    pub async fn list_devices(&self) -> Result<Vec<DeviceMeta>> {
        device::Entity::find()
            .order_by_asc(device::Column::Name)
            .order_by_asc(device::Column::DeviceId)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(device_from_model)
            .collect()
    }

    pub async fn device(&self, device_id: &DeviceId) -> Result<Option<DeviceMeta>> {
        device::Entity::find_by_id(device_id.to_string())
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(device_from_model)
            .transpose()
    }

    pub async fn device_by_external(&self, external_id: &str) -> Result<Option<DeviceMeta>> {
        device::Entity::find()
            .filter(device::Column::ExternalId.eq(external_id))
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(device_from_model)
            .transpose()
    }

    pub async fn window_for_device(
        &self,
        device_id: &DeviceId,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<SoilReading>> {
        reading::Entity::find()
            .filter(reading::Column::DeviceId.eq(device_id.to_string()))
            .filter(reading::Column::TsMs.between(from.timestamp_millis(), to.timestamp_millis()))
            .order_by_asc(reading::Column::TsMs)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(reading_from_model)
            .collect()
    }

    pub async fn latest_for_device(&self, device_id: &DeviceId) -> Result<Option<SoilReading>> {
        reading::Entity::find()
            .filter(reading::Column::DeviceId.eq(device_id.to_string()))
            .order_by_desc(reading::Column::TsMs)
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(reading_from_model)
            .transpose()
    }

    pub async fn latest_usable_for_device(
        &self,
        device_id: &DeviceId,
    ) -> Result<Option<SoilReading>> {
        reading::Entity::find()
            .filter(reading::Column::DeviceId.eq(device_id.to_string()))
            .filter(reading::Column::Quality.is_in(["good", "suspect"]))
            .order_by_desc(reading::Column::TsMs)
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(reading_from_model)
            .transpose()
    }

    pub async fn latest_usable(&self, plot_id: &PlotId) -> Result<Option<SoilReading>> {
        reading::Entity::find()
            .filter(reading::Column::PlotId.eq(plot_id.to_string()))
            .filter(reading::Column::Quality.is_in(["good", "suspect"]))
            .order_by_desc(reading::Column::TsMs)
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(reading_from_model)
            .transpose()
    }

    pub async fn all_alerts(&self) -> Result<Vec<Alert>> {
        alert::Entity::find()
            .order_by_asc(alert::Column::Id)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(alert_from_model)
            .collect()
    }

    pub async fn alerts_for(&self, plot_id: &PlotId) -> Result<Vec<Alert>> {
        alert::Entity::find()
            .filter(alert::Column::PlotId.eq(plot_id.to_string()))
            .order_by_asc(alert::Column::Id)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(alert_from_model)
            .collect()
    }
}

#[async_trait]
impl ReadingSink for OrmPlatform {
    async fn ingest(&self, r: SoilReading) -> Result<()> {
        self.ingest_checked(r).await?;
        Ok(())
    }
}

#[async_trait]
impl ReadingSource for OrmPlatform {
    async fn window(
        &self,
        plot_id: &PlotId,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<ReadingWindow> {
        let readings = reading::Entity::find()
            .filter(reading::Column::PlotId.eq(plot_id.to_string()))
            .filter(reading::Column::TsMs.between(from.timestamp_millis(), to.timestamp_millis()))
            .order_by_asc(reading::Column::TsMs)
            .order_by_asc(reading::Column::DeviceId)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(reading_from_model)
            .collect::<Result<Vec<_>>>()?;

        Ok(ReadingWindow {
            plot_id: *plot_id,
            from,
            to,
            readings,
        })
    }

    async fn latest(&self, plot_id: &PlotId) -> Result<Option<SoilReading>> {
        reading::Entity::find()
            .filter(reading::Column::PlotId.eq(plot_id.to_string()))
            .order_by_desc(reading::Column::TsMs)
            .one(&self.db)
            .await
            .map_err(db_err)?
            .map(reading_from_model)
            .transpose()
    }
}

#[async_trait]
impl AlertSink for OrmPlatform {
    async fn raise(&self, a: Alert) -> Result<()> {
        let message = a.message.trim();
        if message.is_empty() {
            return Err(ContractError::Validation("pesan peringatan kosong".into()));
        }
        if message.chars().count() > MAX_ALERT_MESSAGE_CHARS {
            return Err(ContractError::Validation(
                "pesan peringatan terlalu panjang".into(),
            ));
        }
        let provenance = serde_json::to_string(&a.provenance)
            .map_err(|e| ContractError::Storage(e.to_string()))?;

        let model = alert::ActiveModel {
            id: NotSet,
            plot_id: Set(a.plot_id.to_string()),
            ts_ms: Set(a.ts.timestamp_millis()),
            level: Set(level_text(a.level).to_string()),
            message: Set(message.to_string()),
            provenance: Set(provenance),
        };

        alert::Entity::insert(model)
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

fn encode_json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| ContractError::Storage(e.to_string()))
}

fn decode_json<T: DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|e| ContractError::Storage(e.to_string()))
}

fn plant_from_model(m: plant_profile::Model) -> Result<PlantProfile> {
    let applicable_stages: Vec<GrowthStage> = decode_json(&m.applicable_stages_json)?;
    Ok(PlantProfile {
        plant_id: PlantId::new(m.plant_id),
        display_name: m.display_name,
        applicable_stages,
        notes: m.notes,
    })
}

fn rule_from_model(m: treatment_rule::Model) -> Result<TreatmentRule> {
    let stage: Option<GrowthStage> = m.stage.as_deref().map(decode_json).transpose()?;
    let risk_kind: RiskKind = decode_json(&m.risk_kind)?;
    let min_level: RiskLevel = decode_json(&m.min_level)?;
    let priority: Priority = decode_json(&m.priority)?;
    let authored_by = UserId(parse_uuid(&m.authored_by)?);
    Ok(TreatmentRule {
        rule_id: m.rule_id,
        plant_id: PlantId::new(m.plant_id),
        stage,
        condition: RuleCondition {
            risk_kind,
            min_level,
        },
        action: m.action,
        priority,
        rationale: m.rationale,
        version: m.version,
        authored_by,
        updated_at: parse_time(m.updated_at_ms)?,
    })
}

#[async_trait]
impl PlantCatalog for OrmPlatform {
    async fn list_plants(&self) -> Result<Vec<PlantProfile>> {
        plant_profile::Entity::find()
            .order_by_asc(plant_profile::Column::PlantId)
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(plant_from_model)
            .collect()
    }

    async fn add_plant(&self, profile: PlantProfile) -> Result<()> {
        let existing = plant_profile::Entity::find_by_id(profile.plant_id.0.clone())
            .one(&self.db)
            .await
            .map_err(db_err)?;
        if existing.is_some() {
            return Err(ContractError::Validation(format!(
                "tanaman '{}' sudah terdaftar",
                profile.plant_id
            )));
        }

        let stages_json = encode_json(&profile.applicable_stages)?;
        let model = plant_profile::ActiveModel {
            plant_id: Set(profile.plant_id.0),
            display_name: Set(profile.display_name),
            applicable_stages_json: Set(stages_json),
            notes: Set(profile.notes),
        };
        plant_profile::Entity::insert(model)
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    async fn assign_plot(&self, plot_id: PlotId, plant_id: PlantId) -> Result<()> {
        let exists = plant_profile::Entity::find_by_id(plant_id.0.clone())
            .one(&self.db)
            .await
            .map_err(db_err)?
            .is_some();
        if !exists {
            return Err(ContractError::NotFound(format!(
                "tanaman '{plant_id}' belum terdaftar di katalog"
            )));
        }

        let model = plot_plant::ActiveModel {
            plot_id: Set(plot_id.to_string()),
            plant_id: Set(plant_id.0),
        };
        plot_plant::Entity::insert(model)
            .on_conflict(
                OnConflict::column(plot_plant::Column::PlotId)
                    .update_column(plot_plant::Column::PlantId)
                    .to_owned(),
            )
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    async fn plots_by_plant(&self, plant_id: &PlantId) -> Result<Vec<PlotId>> {
        plot_plant::Entity::find()
            .filter(plot_plant::Column::PlantId.eq(plant_id.0.clone()))
            .all(&self.db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|row| parse_uuid(&row.plot_id).map(PlotId))
            .collect()
    }
}

#[async_trait]
impl RuleRepository for OrmPlatform {
    async fn list_rules(&self, plant_id: &PlantId) -> Result<Vec<TreatmentRule>> {
        let rows = treatment_rule::Entity::find()
            .filter(treatment_rule::Column::PlantId.eq(plant_id.0.clone()))
            .order_by_asc(treatment_rule::Column::RuleId)
            .order_by_asc(treatment_rule::Column::VersionNum)
            .all(&self.db)
            .await
            .map_err(db_err)?;

        let latest_by_id: BTreeMap<String, treatment_rule::Model> =
            rows.into_iter().fold(BTreeMap::new(), |mut acc, row| {
                acc.insert(row.rule_id.clone(), row);
                acc
            });

        latest_by_id.into_values().map(rule_from_model).collect()
    }

    async fn upsert_rule(&self, rule: TreatmentRule) -> Result<()> {
        let latest = treatment_rule::Entity::find()
            .filter(treatment_rule::Column::RuleId.eq(rule.rule_id.clone()))
            .order_by_desc(treatment_rule::Column::VersionNum)
            .one(&self.db)
            .await
            .map_err(db_err)?;
        let next_ver = latest.map_or(1, |m| m.version_num + 1);

        let stage_json = rule.stage.as_ref().map(encode_json).transpose()?;
        let model = treatment_rule::ActiveModel {
            rule_id: Set(rule.rule_id),
            version_num: Set(next_ver),
            plant_id: Set(rule.plant_id.0),
            stage: Set(stage_json),
            risk_kind: Set(encode_json(&rule.condition.risk_kind)?),
            min_level: Set(encode_json(&rule.condition.min_level)?),
            action: Set(rule.action),
            priority: Set(encode_json(&rule.priority)?),
            rationale: Set(rule.rationale),
            version: Set(format!("v{next_ver}")),
            authored_by: Set(rule.authored_by.0.to_string()),
            updated_at_ms: Set(Utc::now().timestamp_millis()),
        };

        treatment_rule::Entity::insert(model)
            .exec(&self.db)
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn orm_plant_catalog_and_rules_persist_and_version() {
        let db = OrmPlatform::open_in_memory().await.unwrap();
        let nanas = PlantId::new("nanas");

        db.add_plant(PlantProfile {
            plant_id: nanas.clone(),
            display_name: "Nanas".into(),
            applicable_stages: vec![GrowthStage::Flowering, GrowthStage::Fruiting],
            notes: Some("Peka genangan".into()),
        })
        .await
        .unwrap();

        assert!(db
            .add_plant(PlantProfile {
                plant_id: nanas.clone(),
                display_name: "Duplikat".into(),
                applicable_stages: vec![],
                notes: None,
            })
            .await
            .is_err());

        let plot_id = PlotId::new();
        db.assign_plot(plot_id, nanas.clone()).await.unwrap();
        assert_eq!(db.plots_by_plant(&nanas).await.unwrap(), vec![plot_id]);
        assert_eq!(db.list_plants().await.unwrap().len(), 1);

        let base_rule = TreatmentRule {
            rule_id: "R-NANAS-1".into(),
            plant_id: nanas.clone(),
            stage: Some(GrowthStage::Flowering),
            condition: RuleCondition {
                risk_kind: RiskKind::Dryness,
                min_level: RiskLevel::High,
            },
            action: "Siram 1x".into(),
            priority: Priority::Normal,
            rationale: "Uji v1".into(),
            version: String::new(),
            authored_by: UserId::new(),
            updated_at: Utc::now(),
        };
        db.upsert_rule(base_rule.clone()).await.unwrap();
        let v1 = db.list_rules(&nanas).await.unwrap();
        assert_eq!(v1.len(), 1);
        assert_eq!(v1[0].version, "v1");

        db.upsert_rule(TreatmentRule {
            action: "Siram 2x".into(),
            priority: Priority::Urgent,
            ..base_rule
        })
        .await
        .unwrap();
        let v2 = db.list_rules(&nanas).await.unwrap();
        assert_eq!(v2.len(), 1);
        assert_eq!(v2[0].version, "v2");
        assert_eq!(v2[0].action, "Siram 2x");
    }
}
