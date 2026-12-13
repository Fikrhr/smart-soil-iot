//! Server Web & IoT Terpadu (`M1 -> M2 -> M3 -> M4 -> M5 -> M6`) tanpa data sensor dummy.
//!
//! Menyatukan:
//! - **Modul 2 (`m2_gateway`)**: Endpoint ESP32 (`POST /api/v1/m2/snapshot` di `:8080` & `:3000`),
//!   Login, Register, Lupa Password, RBAC, Kontrol Perangkat, Offline Buffer, & Manajemen Pengguna.
//! - **Modul 3 (`m3_platform`)**: Web Dashboard Terpadu (`web/`) + penyimpanan ORM (`OrmPlatform`).
//! - **Modul 4 (`m4_analytics`)**: `ThresholdAnalyzer`, Prakiraan (`forecast`), & Preskripsi (`prescription`).
//! - **Modul 5 (`m5_expert`)**: Katalog Tanaman, Basis Pengetahuan Pakar (`/expert/*`), & Rekomendasi.
//! - **Modul 6 (`m6_plugin`)**: Manajemen & eksekusi plugin analitik (`/api/v1/plugins/*`).

use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

use m2_gateway::contracts::PlotMeta as M2PlotMeta;
use m2_gateway::http::{build_router as build_m2_router, DeviceProvisionHook, M2HttpState};
use m2_gateway::m3_forwarder::{deterministic_uuid_from_slug, M3Forwarder};
use m3_platform::devices::DeviceMeta as M3DeviceMeta;
use m3_platform::plots::PlotMeta as M3PlotMeta;
use m3_platform::{api as m3_api, OrmPlatform};
use m4_analytics::analytics::forecast::{forecast_soil, SoilForecastReport};
use m4_analytics::analytics::sqi::SqiCategory;
use m4_analytics::decision::{
    prescribe, AmendmentAction, AmendmentConfig, DecisionConfig, Prescription,
};
use m4_analytics::ThresholdAnalyzer;
use m5_expert::knowledge_base::KnowledgeBaseRuleEvaluator;
use m6_plugin::{NativeLoader, PluginManager, PluginRoot, SourceBuilder};
use soil_contracts::{
    Analyzer, ContractError, DeviceId, GrowthStage, Parameter, PlantCatalog, PlantId, PlantProfile,
    PlotId, Priority, Provenance, ReadingSource, Recommendation, RiskKind, RiskLevel, RiskScore,
    RuleCondition, RuleEvaluator, RuleRepository, TreatmentRule, TrendDirection, UserId,
};

struct OrmProvisionHook {
    platform: Arc<OrmPlatform>,
    catalog: Arc<dyn PlantCatalog>,
}

#[async_trait]
impl DeviceProvisionHook for OrmProvisionHook {
    async fn on_device_provisioned(&self, device_id: &str, name: &str, plot: &M2PlotMeta) {
        sync_m2_device_to_orm(&self.platform, self.catalog.as_ref(), device_id, name, plot).await;
    }
}

fn parse_or_deterministic_uuid(raw: &str) -> uuid::Uuid {
    uuid::Uuid::parse_str(raw.trim()).unwrap_or_else(|_| {
        let det = deterministic_uuid_from_slug(raw);
        uuid::Uuid::parse_str(&det).expect("deterministic UUID RFC 4122 valid")
    })
}

async fn sync_m2_device_to_orm(
    platform: &OrmPlatform,
    catalog: &dyn PlantCatalog,
    device_slug: &str,
    device_name: &str,
    plot: &M2PlotMeta,
) {
    let dev_uuid = DeviceId(parse_or_deterministic_uuid(device_slug));
    let plot_uuid = PlotId(parse_or_deterministic_uuid(&plot.plot_id));
    let plant_opt = {
        let p = plot.plant.trim();
        if p.is_empty() {
            None
        } else {
            Some(p.to_string())
        }
    };

    let m3_plot = M3PlotMeta {
        plot_id: plot_uuid,
        name: plot.name.clone(),
        area_ha: Some(f64::from(plot.area_ha)),
        plant: plant_opt.clone(),
    };
    let _ = platform.register_plot(m3_plot).await;
    let _ = platform
        .register_plot_alias(&plot.plot_id, &plot_uuid)
        .await;

    let m3_dev = M3DeviceMeta {
        device_id: dev_uuid,
        external_id: Some(device_slug.to_string()),
        name: device_name.to_string(),
        region: Some("Kalimantan".to_string()),
        plot_id: Some(plot_uuid),
        plant: plant_opt.clone(),
    };
    let _ = platform.register_device(m3_dev).await;

    if let Some(p) = plant_opt {
        let slug = plant_slug(&p);
        if !slug.is_empty() {
            let _ = catalog.assign_plot(plot_uuid, PlantId::new(slug)).await;
        }
    }
}

/// Membangun router lengkap Smart Soil IoT (M2 + M3 + M4 + M5 + M6) tanpa data sensor dummy.
pub async fn build_unified_router(
    platform: Arc<OrmPlatform>,
    m3_forwarder: Option<M3Forwarder>,
) -> (Router, M2HttpState) {
    let expert_catalog: Arc<dyn PlantCatalog> = platform.clone();
    let expert_rules: Arc<dyn RuleRepository> = platform.clone();
    seed_expert_knowledge(expert_catalog.as_ref(), expert_rules.as_ref()).await;

    let hook = Arc::new(OrmProvisionHook {
        platform: platform.clone(),
        catalog: expert_catalog.clone(),
    });
    let m2_state = M2HttpState::new_default()
        .with_m3_forwarder(m3_forwarder)
        .with_provision_hook(Some(hook));

    // Sinkronkan metadata perangkat fisik awal (esp32-gambut-01) ke OrmPlatform dengan 0 pembacaan sensor.
    let initial_devices: Vec<(String, String, M2PlotMeta)> = {
        let snap = m2_state.snapshot.lock().unwrap();
        snap.registry
            .daftar_semua()
            .into_iter()
            .filter_map(|d| {
                snap.kepemilikan
                    .plot_of(&d.id)
                    .cloned()
                    .map(|p| (d.id, d.nama, p))
            })
            .collect()
    };
    for (dev_id, dev_name, plot_meta) in initial_devices {
        sync_m2_device_to_orm(
            &platform,
            expert_catalog.as_ref(),
            &dev_id,
            &dev_name,
            &plot_meta,
        )
        .await;
    }

    let expert_reco_router = Router::new()
        .route("/api/v1/recommendations", get(expert_recommendations))
        .with_state(ExpertRecoState {
            platform: platform.clone(),
            catalog: expert_catalog.clone(),
            rules: expert_rules.clone(),
        });
    let expert_router =
        m5_expert::api::router(expert_catalog, expert_rules.clone()).merge(expert_reco_router);

    let m4_extra_routes = Router::new()
        .route(
            "/api/v1/mode",
            get(|| async { Json(json!({ "auth_required": true })) }),
        )
        .route("/api/v1/plots/{id}/forecast", get(forecast_plot))
        .route("/api/v1/devices/{id}/forecast", get(forecast_device))
        .route("/api/v1/plots/{id}/prescription", get(prescription_plot))
        .route(
            "/api/v1/devices/{id}/prescription",
            get(prescription_device),
        )
        .with_state(platform.clone());

    let plugin_routes = plugin_router(platform.clone(), expert_rules).await;

    let app = m3_api::router_with_analyzer(platform, None, Some(Arc::new(ThresholdAnalyzer)))
        .merge(build_m2_router(m2_state.clone()))
        .merge(m4_extra_routes)
        .merge(plugin_routes)
        .nest("/expert", expert_router);

    (app, m2_state)
}

/// Menjalankan server utama bersama (Web Dashboard di `:3000` & Endpoint ESP32 M1 di `:8080`).
pub async fn run_unified_server() -> std::io::Result<()> {
    let web_port: u16 = std::env::var("WEB_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(3000);
    let m2_port: u16 = std::env::var("M2_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(8080);

    let (platform, db_label) = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => {
            let orm = OrmPlatform::connect(&url)
                .await
                .expect("gagal terhubung ke DATABASE_URL");
            (Arc::new(orm), url)
        }
        _ => {
            let orm = OrmPlatform::open_in_memory()
                .await
                .expect("gagal menyiapkan database ORM");
            (
                Arc::new(orm),
                "SQLite ORM (bersih tanpa data sensor dummy)".to_string(),
            )
        }
    };

    let forwarder = M3Forwarder::from_base_url(&format!("http://127.0.0.1:{web_port}"), None).ok();
    let (app_web, _) = build_unified_router(platform, forwarder).await;
    let app_esp32 = app_web.clone();

    let listener_web = tokio::net::TcpListener::bind(format!("0.0.0.0:{web_port}")).await?;
    let listener_esp32 = tokio::net::TcpListener::bind(format!("0.0.0.0:{m2_port}")).await?;

    println!("==========================================================");
    println!("Smart Soil IoT - Server Utama Terpadu (M1 - M6)");
    println!("Database ORM      : {db_label}");
    println!("Web Dashboard     : http://localhost:{web_port}");
    println!("Login & Register  : Aktif (/api/auth/login, /api/auth/register)");
    println!("ESP32 M1 Endpoint : POST http://0.0.0.0:{m2_port}/api/v1/m2/snapshot");
    println!("Data Awal Sensor  : 0 pembacaan (menunggu data asli ESP32 Modul 1)");
    println!("==========================================================");

    let srv_web = axum::serve(listener_web, app_web);
    let srv_esp32 = axum::serve(listener_esp32, app_esp32);
    let _ = tokio::join!(srv_web, srv_esp32);
    Ok(())
}

/* ==================== JEMBATAN ENDPOINT M4, M5, & M6 UNTUK WEB TERPADU ==================== */

#[derive(Deserialize)]
struct RangeQuery {
    hours: Option<i64>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

fn resolve_range(q: &RangeQuery) -> (DateTime<Utc>, DateTime<Utc>) {
    let to = q.to.unwrap_or_else(Utc::now);
    let hours = q.hours.unwrap_or(24).clamp(1, 24 * 366);
    let from = q.from.unwrap_or_else(|| to - Duration::hours(hours));
    (from, to)
}

#[derive(Serialize)]
struct SqiDto {
    score: f64,
    category: &'static str,
}

fn sqi_category_str(c: SqiCategory) -> &'static str {
    match c {
        SqiCategory::Excellent => "Excellent",
        SqiCategory::Good => "Good",
        SqiCategory::Moderate => "Moderate",
        SqiCategory::Critical => "Critical",
    }
}

#[derive(Serialize)]
struct ParamForecastDto {
    parameter: Parameter,
    horizon_hours: f32,
    baseline_value: f32,
    predicted_value: f32,
    lower_bound: f32,
    upper_bound: f32,
    slope_per_hour: f32,
    direction: TrendDirection,
    confidence: f32,
}

#[derive(Serialize)]
struct HorizonDto {
    horizon_hours: f32,
    target_ts: DateTime<Utc>,
    parameters: Vec<ParamForecastDto>,
    predicted_sqi: Option<SqiDto>,
    predicted_risks: Vec<RiskScore>,
    dominant_risk: Option<RiskScore>,
    confidence: f32,
}

#[derive(Serialize)]
struct ThresholdEtaDto {
    kind: RiskKind,
    threshold_value: f32,
    estimated_hours: f32,
}

#[derive(Serialize)]
struct ForecastReportDto {
    reference_ts: DateTime<Utc>,
    sample_count: usize,
    horizons: Vec<HorizonDto>,
    threshold_etas: Vec<ThresholdEtaDto>,
}

impl From<SoilForecastReport> for ForecastReportDto {
    fn from(r: SoilForecastReport) -> Self {
        Self {
            reference_ts: r.reference_ts,
            sample_count: r.sample_count,
            horizons: r
                .horizons
                .into_iter()
                .map(|h| HorizonDto {
                    horizon_hours: h.horizon_hours,
                    target_ts: h.target_ts,
                    parameters: h
                        .parameters
                        .into_iter()
                        .map(|p| ParamForecastDto {
                            parameter: p.parameter,
                            horizon_hours: p.horizon_hours,
                            baseline_value: p.baseline_value,
                            predicted_value: p.predicted_value,
                            lower_bound: p.lower_bound,
                            upper_bound: p.upper_bound,
                            slope_per_hour: p.slope_per_hour,
                            direction: p.direction,
                            confidence: p.confidence.value(),
                        })
                        .collect(),
                    predicted_sqi: h.predicted_sqi.map(|s| SqiDto {
                        score: s.score,
                        category: sqi_category_str(s.category),
                    }),
                    predicted_risks: h.predicted_risks,
                    dominant_risk: h.dominant_risk,
                    confidence: h.confidence.value(),
                })
                .collect(),
            threshold_etas: r
                .threshold_etas
                .into_iter()
                .map(|e| ThresholdEtaDto {
                    kind: e.kind,
                    threshold_value: e.threshold_value,
                    estimated_hours: e.estimated_hours,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct IrrigationDto {
    water_volume_liters_per_m2: f32,
    recommended_duration_minutes: u32,
    moisture_deficit_pct: f32,
    reason: String,
}

#[derive(Serialize)]
struct AmendmentDto {
    action_label: &'static str,
    grams_per_m2: f32,
    target_ph: f32,
    rationale: String,
}

#[derive(Serialize)]
struct PrescriptionDto {
    sample_count: usize,
    current_moisture_pct: f32,
    mean_ph: f32,
    irrigation: Option<IrrigationDto>,
    amendment: Option<AmendmentDto>,
    confidence: f32,
    provenance: Provenance,
}

fn prescription_to_dto(p: Prescription) -> PrescriptionDto {
    PrescriptionDto {
        sample_count: p.sample_count,
        current_moisture_pct: p.current_moisture_pct,
        mean_ph: p.mean_ph,
        irrigation: p.irrigation.map(|i| IrrigationDto {
            water_volume_liters_per_m2: i.water_volume_liters_per_m2,
            recommended_duration_minutes: i.recommended_duration_minutes,
            moisture_deficit_pct: i.moisture_deficit_pct,
            reason: i.reason,
        }),
        amendment: p.amendment.map(|a| match a {
            AmendmentAction::ApplyAgriculturalLime {
                grams_per_m2,
                target_ph,
                rationale,
            } => AmendmentDto {
                action_label: "Tabur Kapur Dolomit",
                grams_per_m2,
                target_ph,
                rationale,
            },
            AmendmentAction::ApplyElementalSulfur {
                grams_per_m2,
                target_ph,
                rationale,
            } => AmendmentDto {
                action_label: "Tabur Belerang Elemental",
                grams_per_m2,
                target_ph,
                rationale,
            },
        }),
        confidence: p.confidence.value(),
        provenance: p.provenance,
    }
}

fn plant_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

async fn forecast_plot(
    State(platform): State<Arc<OrmPlatform>>,
    Path(plot_id): Path<PlotId>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<ForecastReportDto>, StatusCode> {
    let (from, to) = resolve_range(&q);
    let window = platform.window(&plot_id, from, to).await.map_err(|err| {
        eprintln!("[forecast_plot] gagal membaca window {plot_id}: {err}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let report = forecast_soil(&window).map_err(|err| {
        eprintln!("[forecast_plot] gagal menghitung prakiraan {plot_id}: {err}");
        StatusCode::BAD_REQUEST
    })?;
    Ok(Json(ForecastReportDto::from(report)))
}

async fn forecast_device(
    State(platform): State<Arc<OrmPlatform>>,
    Path(device_id): Path<DeviceId>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<ForecastReportDto>, StatusCode> {
    let dev = platform
        .device(&device_id)
        .await
        .map_err(|err| {
            eprintln!("[forecast_device] gagal membaca perangkat {device_id}: {err}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    let plot_id = dev.plot_id.ok_or(StatusCode::NOT_FOUND)?;
    forecast_plot(State(platform), Path(plot_id), Query(q)).await
}

async fn prescription_plot(
    State(platform): State<Arc<OrmPlatform>>,
    Path(plot_id): Path<PlotId>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<PrescriptionDto>, StatusCode> {
    let (from, to) = resolve_range(&q);
    let window = platform.window(&plot_id, from, to).await.map_err(|err| {
        eprintln!("[prescription_plot] gagal membaca window {plot_id}: {err}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let cfg = DecisionConfig {
        amendment: AmendmentConfig::peatland(),
        ..Default::default()
    };
    let rx = prescribe(&window, &cfg).map_err(|err| {
        eprintln!("[prescription_plot] gagal menghitung preskripsi {plot_id}: {err}");
        StatusCode::BAD_REQUEST
    })?;
    Ok(Json(prescription_to_dto(rx)))
}

async fn prescription_device(
    State(platform): State<Arc<OrmPlatform>>,
    Path(device_id): Path<DeviceId>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<PrescriptionDto>, StatusCode> {
    let dev = platform
        .device(&device_id)
        .await
        .map_err(|err| {
            eprintln!("[prescription_device] gagal membaca perangkat {device_id}: {err}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    let plot_id = dev.plot_id.ok_or(StatusCode::NOT_FOUND)?;
    prescription_plot(State(platform), Path(plot_id), Query(q)).await
}

#[derive(Clone)]
struct ExpertRecoState {
    platform: Arc<OrmPlatform>,
    catalog: Arc<dyn PlantCatalog>,
    rules: Arc<dyn RuleRepository>,
}

#[derive(Deserialize)]
struct RecoQuery {
    stage: Option<GrowthStage>,
    hours: Option<i64>,
}

#[derive(Serialize)]
struct PlotRecoDto {
    plot_id: PlotId,
    plot_name: String,
    area_ha: Option<f64>,
    plant_id: Option<String>,
    plant_name: Option<String>,
    stage: GrowthStage,
    sample_count: usize,
    risks: Vec<RiskScore>,
    recommendation: Option<Recommendation>,
    message: Option<String>,
}

async fn expert_recommendations(
    State(st): State<ExpertRecoState>,
    Query(q): Query<RecoQuery>,
) -> Result<Json<Vec<PlotRecoDto>>, StatusCode> {
    let stage = q.stage.unwrap_or(GrowthStage::Vegetative);
    let hours = q.hours.unwrap_or(24).clamp(1, 24 * 366);
    let to = Utc::now();
    let from = to - Duration::hours(hours);

    let plots = st
        .platform
        .list_plots()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let catalog_plants = st
        .catalog
        .list_plants()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let analyzer = ThresholdAnalyzer;
    let evaluator = KnowledgeBaseRuleEvaluator::new(st.rules.clone());

    let mut out = Vec::with_capacity(plots.len());
    for plot in plots {
        let mut resolved_plant_id = plot
            .plant
            .as_deref()
            .map(plant_slug)
            .filter(|s| !s.is_empty());

        if resolved_plant_id.is_none() {
            for p in &catalog_plants {
                if let Ok(assigned) = st.catalog.plots_by_plant(&p.plant_id).await {
                    if assigned.contains(&plot.plot_id) {
                        resolved_plant_id = Some(p.plant_id.0.clone());
                        break;
                    }
                }
            }
        }

        let plant_name = resolved_plant_id.as_deref().map(|pid| {
            catalog_plants
                .iter()
                .find(|p| p.plant_id.0 == pid)
                .map(|p| p.display_name.clone())
                .or_else(|| plot.plant.clone())
                .unwrap_or_else(|| pid.to_string())
        });

        let window = match st.platform.window(&plot.plot_id, from, to).await {
            Ok(w) => w,
            Err(_) => {
                out.push(PlotRecoDto {
                    plot_id: plot.plot_id,
                    plot_name: plot.name,
                    area_ha: plot.area_ha,
                    plant_id: resolved_plant_id,
                    plant_name,
                    stage,
                    sample_count: 0,
                    risks: vec![],
                    recommendation: None,
                    message: Some("Gagal membaca data sensor petak.".into()),
                });
                continue;
            }
        };

        let sample_count = window.readings.len();
        if sample_count == 0 {
            out.push(PlotRecoDto {
                plot_id: plot.plot_id,
                plot_name: plot.name,
                area_ha: plot.area_ha,
                plant_id: resolved_plant_id,
                plant_name,
                stage,
                sample_count: 0,
                risks: vec![],
                recommendation: None,
                message: Some("Menunggu data sensor asli dari ESP32 Modul 1.".into()),
            });
            continue;
        }

        match analyzer.analyze(&window).await {
            Ok(analysis) => {
                let (recommendation, message) = match &resolved_plant_id {
                    Some(pid) => match evaluator
                        .evaluate(&PlantId::new(pid.clone()), stage, &analysis)
                        .await
                    {
                        Ok(rec) => (Some(rec), None),
                        Err(e) => (None, Some(format!("Evaluasi pakar gagal: {e}"))),
                    },
                    None => (
                        None,
                        Some(
                            "Tanaman petak belum ditentukan; tandai petak di Filter Petak.".into(),
                        ),
                    ),
                };
                out.push(PlotRecoDto {
                    plot_id: plot.plot_id,
                    plot_name: plot.name,
                    area_ha: plot.area_ha,
                    plant_id: resolved_plant_id,
                    plant_name,
                    stage,
                    sample_count: analysis.sample_count,
                    risks: analysis.risks,
                    recommendation,
                    message,
                });
            }
            Err(e) => {
                out.push(PlotRecoDto {
                    plot_id: plot.plot_id,
                    plot_name: plot.name,
                    area_ha: plot.area_ha,
                    plant_id: resolved_plant_id,
                    plant_name,
                    stage,
                    sample_count,
                    risks: vec![],
                    recommendation: None,
                    message: Some(format!("Analisis belum tersedia: {e}")),
                });
            }
        }
    }

    Ok(Json(out))
}

async fn seed_expert_knowledge(catalog: &dyn PlantCatalog, rules: &dyn RuleRepository) {
    let nanas = PlantId::new("nanas");
    let padi = PlantId::new("padi-gambut");

    let _ = catalog
        .add_plant(PlantProfile {
            plant_id: nanas.clone(),
            display_name: "Nanas".into(),
            applicable_stages: vec![GrowthStage::Flowering, GrowthStage::Fruiting],
            notes: Some("Peka genangan air; butuh drainase baik".into()),
        })
        .await;
    let _ = catalog
        .add_plant(PlantProfile {
            plant_id: padi.clone(),
            display_name: "Padi Gambut".into(),
            applicable_stages: vec![],
            notes: Some("Toleran kelembapan tinggi".into()),
        })
        .await;

    let nanas_rules = rules.list_rules(&nanas).await.unwrap_or_default();
    if !nanas_rules.iter().any(|r| r.rule_id == "R-NANAS-DRY-1") {
        let _ = rules
            .upsert_rule(TreatmentRule {
                rule_id: "R-NANAS-DRY-1".into(),
                plant_id: nanas,
                stage: Some(GrowthStage::Flowering),
                condition: RuleCondition {
                    risk_kind: RiskKind::Dryness,
                    min_level: RiskLevel::High,
                },
                action: "Siram nanas 2x sehari selama fase berbunga".into(),
                priority: Priority::Urgent,
                rationale: "Nanas sensitif kekeringan saat berbunga; risiko gagal bakal buah"
                    .into(),
                version: String::new(),
                authored_by: UserId::new(),
                updated_at: Utc::now(),
            })
            .await;
    }

    let padi_rules = rules.list_rules(&padi).await.unwrap_or_default();
    if !padi_rules.iter().any(|r| r.rule_id == "R-PADI-WET-1") {
        let _ = rules
            .upsert_rule(TreatmentRule {
                rule_id: "R-PADI-WET-1".into(),
                plant_id: padi,
                stage: None,
                condition: RuleCondition {
                    risk_kind: RiskKind::Waterlogging,
                    min_level: RiskLevel::Medium,
                },
                action: "Buka saluran drainase tersier untuk menurunkan tinggi muka air".into(),
                priority: Priority::Normal,
                rationale: "Genangan berkepanjangan menurunkan aerasi akar padi gambut".into(),
                version: String::new(),
                authored_by: UserId::new(),
                updated_at: Utc::now(),
            })
            .await;
    }
}

/// M6 plugin routes (`/api/v1/plugins/*`) backed by plugins loaded at runtime from the plugin
/// directory (`M6_PLUGIN_DIR`, else the `m6_plugin` default). Stored-reading runs read the M3
/// platform through [`ReadingSource`]; the M5 knowledge-base evaluator is installed as a static
/// plugin so runs still produce recommendations.
async fn plugin_router(platform: Arc<OrmPlatform>, rules: Arc<dyn RuleRepository>) -> Router {
    let root = PluginRoot::resolve(None);
    if let Some(reason) = &root.fallback_reason {
        println!("Plugin M6         : fallback ({reason})");
    }
    let loaded = tokio::task::spawn_blocking(move || {
        let mut manager = PluginManager::open(
            root,
            NativeLoader::with_source_builds(SourceBuilder::default()),
        )?;
        manager
            .registry_mut()
            .install(&KnowledgeBaseRuleEvaluator::new(rules))?;
        let report = manager.load_all()?;
        Ok::<_, ContractError>((manager, report))
    })
    .await;

    match loaded {
        Ok(Ok((manager, report))) => {
            println!(
                "Plugin M6         : {} dimuat dari {}",
                report.loaded.len(),
                manager.root().display()
            );
            for (id, reason) in &report.failed {
                println!("Plugin M6 gagal   : {id}: {reason}");
            }
            let readings: Arc<dyn ReadingSource> = platform;
            m6_plugin::api::router_with_readings(
                Arc::new(std::sync::RwLock::new(manager)),
                Some(readings),
            )
        }
        Ok(Err(error)) => {
            println!("Plugin M6         : tidak aktif ({error})");
            Router::new()
        }
        Err(error) => {
            println!("Plugin M6         : tidak aktif ({error})");
            Router::new()
        }
    }
}
