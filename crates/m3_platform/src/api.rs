use crate::aggregate::{
    auto_interval_secs, bucketize, period_change, rank_by_mean, sensor_health, summarize, Bucket,
    Change, Health, ParamSummary,
};
use crate::alerts::{filter_and_dedupe, AlertFilter};
use crate::devices::DeviceMeta;
use crate::overview::{build_plot_overview, OverviewWindow, PlotOverview};
use crate::plots::{NewPlot, PlotMeta};
use crate::OrmPlatform;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use soil_contracts::{
    Alert, AlertLevel, AlertSink, AnalysisResult, Analyzer, ContractError, DeviceId, Parameter,
    PlotId, Provenance, ReadingSource, RiskKind, RiskLevel, RiskScore, SoilReading,
};
use std::sync::Arc;

const DASHBOARD_HTML: &str = include_str!("../../../web/index.html");
const DASHBOARD_CSS: &str = include_str!("../../../web/style.css");
const DASHBOARD_JS: &str = include_str!("../../../web/script.js");

const CSS_TOKENS: &str = include_str!("../../../web/css/tokens.css");
const CSS_COMPONENTS: &str = include_str!("../../../web/css/components.css");
const CSS_LAYOUT: &str = include_str!("../../../web/css/layout.css");
const CSS_MODULES: &str = include_str!("../../../web/css/modules.css");

const JS_CONSTANTS: &str = include_str!("../../../web/js/constants.js");
const JS_PURE: &str = include_str!("../../../web/js/pure.js");
const JS_API: &str = include_str!("../../../web/js/api.js");
const JS_CHARTS: &str = include_str!("../../../web/js/charts.js");
const JS_EXPERT: &str = include_str!("../../../web/js/expert.js");
const JS_PLUGINS: &str = include_str!("../../../web/js/plugins.js");

const DEFAULT_EXPECTED_SECS: i64 = 30;
const MAX_RANGE_HOURS: i64 = 24 * 366;
const DEFAULT_RANGE_HOURS: i64 = 24;
const DEFAULT_SLOTS: usize = 24;
const MAX_SLOTS: usize = 240;
const MAX_COMPARE_PLOTS: usize = 20;
const MAX_BATCH_READINGS: usize = 5_000;
const OVERVIEW_ALERT_COOLDOWN_SECS: i64 = 1800;
const OVERVIEW_ALERT_LIMIT: usize = 200;

#[derive(Clone)]
struct AppState {
    platform: Arc<OrmPlatform>,
    ingest_token: Option<String>,
    analyzer: Option<Arc<dyn Analyzer>>,
}

/// Router tanpa autentikasi (untuk demo dan tes).
pub fn router(platform: Arc<OrmPlatform>) -> Router {
    router_with_analyzer(platform, None, None)
}

/// Router dengan token pengiriman data (dipakai M2 lewat HTTP).
pub fn router_with_token(platform: Arc<OrmPlatform>, ingest_token: Option<String>) -> Router {
    router_with_analyzer(platform, ingest_token, None)
}

/// Router lengkap dengan token M2 dan plugin analitik M4 (`Analyzer`).
pub fn router_with_analyzer(
    platform: Arc<OrmPlatform>,
    ingest_token: Option<String>,
    analyzer: Option<Arc<dyn Analyzer>>,
) -> Router {
    let state = AppState {
        platform,
        ingest_token,
        analyzer,
    };
    Router::new()
        .route("/", get(dashboard))
        .route("/style.css", get(style_css))
        .route("/script.js", get(script_js))
        .route("/css/{file}", get(css_module))
        .route("/js/{file}", get(js_module))
        .route("/api/v1/overview", get(overview))
        .route("/api/v1/plots", get(list_plots).post(create_plot))
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/devices/{id}/latest", get(latest_device))
        .route("/api/v1/devices/{id}/series", get(series_device))
        .route("/api/v1/devices/{id}/health", get(health_device))
        .route("/api/v1/devices/{id}/analysis", get(analysis_device))
        .route("/api/v1/plots/{id}/latest", get(latest))
        .route("/api/v1/plots/{id}/series", get(series))
        .route("/api/v1/plots/{id}/health", get(health))
        .route("/api/v1/plots/{id}/analysis", get(analysis_plot))
        .route("/api/v1/alerts", get(alerts))
        .route("/api/v1/compare", get(compare))
        .route("/api/v1/compare/devices", get(compare_devices))
        .route("/api/v1/readings", post(post_reading))
        .route("/api/v1/readings/batch", post(post_batch))
        .with_state(state)
}

#[derive(Debug)]
struct ApiError(ContractError);

impl From<ContractError> for ApiError {
    fn from(e: ContractError) -> Self {
        Self(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0 {
            ContractError::Validation(_) => StatusCode::BAD_REQUEST,
            ContractError::NotFound(_) => StatusCode::NOT_FOUND,
            ContractError::Unauthorized => StatusCode::UNAUTHORIZED,
            ContractError::Plugin(_) => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = serde_json::json!({ "error": self.0.to_string() });
        (status, Json(body)).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

fn bad_request(msg: &str) -> ApiError {
    ApiError(ContractError::Validation(msg.to_string()))
}

fn clamp_hours(hours: Option<i64>) -> i64 {
    hours
        .unwrap_or(DEFAULT_RANGE_HOURS)
        .clamp(1, MAX_RANGE_HOURS)
}

async fn dashboard() -> Html<&'static str> {
    Html(DASHBOARD_HTML)
}

async fn style_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        DASHBOARD_CSS,
    )
}

async fn script_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        DASHBOARD_JS,
    )
}

async fn css_module(Path(file): Path<String>) -> Response {
    let content = match file.as_str() {
        "tokens.css" => CSS_TOKENS,
        "components.css" => CSS_COMPONENTS,
        "layout.css" => CSS_LAYOUT,
        "modules.css" => CSS_MODULES,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], content).into_response()
}

async fn js_module(Path(file): Path<String>) -> Response {
    let content = match file.as_str() {
        "constants.js" => JS_CONSTANTS,
        "pure.js" => JS_PURE,
        "api.js" => JS_API,
        "charts.js" => JS_CHARTS,
        "expert.js" => JS_EXPERT,
        "plugins.js" => JS_PLUGINS,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        content,
    )
        .into_response()
}

async fn list_plots(State(s): State<AppState>) -> ApiResult<Vec<PlotMeta>> {
    Ok(Json(s.platform.list_plots().await?))
}

async fn create_plot(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(new): Json<NewPlot>,
) -> Result<(StatusCode, Json<PlotMeta>), ApiError> {
    check_token(&s, &headers)?;
    let meta = PlotMeta::from_new(new)?;
    s.platform.register_plot(meta.clone()).await?;
    Ok((StatusCode::CREATED, Json(meta)))
}

async fn list_devices(State(s): State<AppState>) -> ApiResult<Vec<DeviceMeta>> {
    Ok(Json(s.platform.list_devices().await?))
}

async fn latest_device(
    State(s): State<AppState>,
    Path(id): Path<DeviceId>,
) -> ApiResult<SoilReading> {
    let reading = s
        .platform
        .latest_usable_for_device(&id)
        .await?
        .ok_or_else(|| {
            ContractError::NotFound(format!("belum ada data layak pakai untuk perangkat {id}"))
        })?;
    Ok(Json(reading))
}

async fn latest(State(s): State<AppState>, Path(id): Path<PlotId>) -> ApiResult<SoilReading> {
    let reading = s.platform.latest_usable(&id).await?.ok_or_else(|| {
        ContractError::NotFound(format!("belum ada data layak pakai untuk petak {id}"))
    })?;
    Ok(Json(reading))
}

#[derive(Deserialize)]
struct SeriesQuery {
    param: Parameter,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    interval_secs: Option<i64>,
}

#[derive(Serialize)]
struct SeriesResponse {
    plot_id: PlotId,
    parameter: Parameter,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    interval_secs: i64,
    buckets: Vec<Bucket>,
    change: Option<Change>,
}

#[derive(Serialize)]
struct DeviceSeriesResponse {
    device_id: DeviceId,
    plot_id: Option<PlotId>,
    parameter: Parameter,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    interval_secs: i64,
    buckets: Vec<Bucket>,
    change: Option<Change>,
}

fn parse_series_range(q: &SeriesQuery) -> Result<(DateTime<Utc>, DateTime<Utc>, i64), ApiError> {
    let to = q.to.unwrap_or_else(Utc::now);
    let from = q.from.unwrap_or(to - Duration::hours(DEFAULT_RANGE_HOURS));
    if from >= to {
        return Err(bad_request("'from' harus lebih awal dari 'to'"));
    }
    if to - from > Duration::hours(MAX_RANGE_HOURS) {
        return Err(bad_request("rentang waktu maksimal 366 hari"));
    }
    let interval = q
        .interval_secs
        .unwrap_or_else(|| auto_interval_secs((to - from).num_seconds()));
    if interval <= 0 {
        return Err(bad_request("interval_secs harus > 0"));
    }
    Ok((from, to, interval))
}

fn build_series(
    readings: &[SoilReading],
    param: Parameter,
    interval: i64,
) -> (Vec<Bucket>, Option<Change>) {
    let points: Vec<(DateTime<Utc>, f32)> = readings
        .iter()
        .filter(|r| r.is_usable())
        .map(|r| (r.ts, r.value(param)))
        .collect();
    let buckets = bucketize(&points, interval);
    let change = period_change(&buckets);
    (buckets, change)
}

async fn series(
    State(s): State<AppState>,
    Path(id): Path<PlotId>,
    Query(q): Query<SeriesQuery>,
) -> ApiResult<SeriesResponse> {
    let (from, to, interval) = parse_series_range(&q)?;
    let window = s.platform.window(&id, from, to).await?;
    let (buckets, change) = build_series(&window.readings, q.param, interval);
    Ok(Json(SeriesResponse {
        plot_id: id,
        parameter: q.param,
        from,
        to,
        interval_secs: interval,
        buckets,
        change,
    }))
}

async fn series_device(
    State(s): State<AppState>,
    Path(id): Path<DeviceId>,
    Query(q): Query<SeriesQuery>,
) -> ApiResult<DeviceSeriesResponse> {
    let (from, to, interval) = parse_series_range(&q)?;
    let device = s
        .platform
        .device(&id)
        .await?
        .ok_or_else(|| ContractError::NotFound(format!("perangkat {id} tidak ditemukan")))?;
    let readings = s.platform.window_for_device(&id, from, to).await?;
    let plot_id = readings.first().map(|r| r.plot_id).or(device.plot_id);
    let (buckets, change) = build_series(&readings, q.param, interval);
    Ok(Json(DeviceSeriesResponse {
        device_id: id,
        plot_id,
        parameter: q.param,
        from,
        to,
        interval_secs: interval,
        buckets,
        change,
    }))
}

#[derive(Deserialize)]
struct HealthQuery {
    expected_interval_secs: Option<i64>,
}

#[derive(Serialize)]
struct HealthResponse {
    plot_id: PlotId,
    device_id: Option<DeviceId>,
    #[serde(flatten)]
    health: Health,
}

#[derive(Serialize)]
struct DeviceHealthResponse {
    device_id: DeviceId,
    plot_id: Option<PlotId>,
    #[serde(flatten)]
    health: Health,
}

async fn health(
    State(s): State<AppState>,
    Path(id): Path<PlotId>,
    Query(q): Query<HealthQuery>,
) -> ApiResult<HealthResponse> {
    let now = Utc::now();
    let expected = q.expected_interval_secs.unwrap_or(DEFAULT_EXPECTED_SECS);
    let recent = s
        .platform
        .window(&id, now - Duration::hours(DEFAULT_RANGE_HOURS), now)
        .await?
        .readings;
    let readings = if recent.is_empty() {
        s.platform.latest(&id).await?.into_iter().collect()
    } else {
        recent
    };
    let device_id = readings.last().map(|r| r.device_id);
    Ok(Json(HealthResponse {
        plot_id: id,
        device_id,
        health: sensor_health(&readings, now, expected),
    }))
}

async fn health_device(
    State(s): State<AppState>,
    Path(id): Path<DeviceId>,
    Query(q): Query<HealthQuery>,
) -> ApiResult<DeviceHealthResponse> {
    let device = s
        .platform
        .device(&id)
        .await?
        .ok_or_else(|| ContractError::NotFound(format!("perangkat {id} tidak ditemukan")))?;
    let now = Utc::now();
    let expected = q
        .expected_interval_secs
        .unwrap_or(DEFAULT_EXPECTED_SECS)
        .max(1);
    let recent = s
        .platform
        .window_for_device(&id, now - Duration::hours(DEFAULT_RANGE_HOURS), now)
        .await?;
    let readings = if recent.is_empty() {
        s.platform
            .latest_for_device(&id)
            .await?
            .into_iter()
            .collect()
    } else {
        recent
    };
    Ok(Json(DeviceHealthResponse {
        device_id: id,
        plot_id: device.plot_id,
        health: sensor_health(&readings, now, expected),
    }))
}

#[derive(Deserialize)]
struct AnalysisQuery {
    hours: Option<i64>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

fn parse_analysis_range(q: &AnalysisQuery) -> Result<(DateTime<Utc>, DateTime<Utc>), ApiError> {
    let to = q.to.unwrap_or_else(Utc::now);
    let from = q
        .from
        .unwrap_or_else(|| to - Duration::hours(clamp_hours(q.hours)));
    if from >= to {
        return Err(bad_request("'from' harus lebih awal dari 'to'"));
    }
    if to - from > Duration::hours(MAX_RANGE_HOURS) {
        return Err(bad_request("rentang waktu maksimal 366 hari"));
    }
    Ok((from, to))
}

async fn run_analysis(
    state: &AppState,
    plot_id: PlotId,
    q: &AnalysisQuery,
) -> ApiResult<AnalysisResult> {
    let analyzer = state
        .analyzer
        .as_ref()
        .ok_or_else(|| ContractError::Plugin("analyzer M4 belum terpasang".into()))?;
    let (from, to) = parse_analysis_range(q)?;
    let window = state.platform.window(&plot_id, from, to).await?;
    let result = analyzer.analyze(&window).await?;
    Ok(Json(result))
}

async fn analysis_plot(
    State(s): State<AppState>,
    Path(id): Path<PlotId>,
    Query(q): Query<AnalysisQuery>,
) -> ApiResult<AnalysisResult> {
    run_analysis(&s, id, &q).await
}

async fn analysis_device(
    State(s): State<AppState>,
    Path(id): Path<DeviceId>,
    Query(q): Query<AnalysisQuery>,
) -> ApiResult<AnalysisResult> {
    let device = s
        .platform
        .device(&id)
        .await?
        .ok_or_else(|| ContractError::NotFound(format!("perangkat {id} tidak ditemukan")))?;
    let plot_id = device.plot_id.ok_or_else(|| {
        ContractError::NotFound(format!("perangkat {id} belum terhubung ke petak"))
    })?;
    run_analysis(&s, plot_id, &q).await
}

async fn alerts(State(s): State<AppState>, Query(f): Query<AlertFilter>) -> ApiResult<Vec<Alert>> {
    let all = s.platform.all_alerts().await?;
    Ok(Json(filter_and_dedupe(&all, &f)))
}

#[derive(Deserialize)]
struct CompareQuery {
    plots: String,
    param: Parameter,
    hours: Option<i64>,
}

fn parse_plot_ids(raw: &str) -> Result<Vec<PlotId>, ApiError> {
    let ids: Vec<PlotId> = raw
        .split(',')
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| {
            text.parse::<uuid::Uuid>()
                .map(PlotId)
                .map_err(|_| bad_request("id petak tidak valid"))
        })
        .collect::<Result<_, _>>()?;
    if ids.is_empty() {
        return Err(bad_request("parameter 'plots' tidak boleh kosong"));
    }
    if ids.len() > MAX_COMPARE_PLOTS {
        return Err(bad_request("terlalu banyak petak untuk dibandingkan"));
    }
    Ok(ids)
}

async fn compare(
    State(s): State<AppState>,
    Query(q): Query<CompareQuery>,
) -> ApiResult<Vec<ParamSummary>> {
    let hours = clamp_hours(q.hours);
    let ids = parse_plot_ids(&q.plots)?;
    let now = Utc::now();
    let mut summaries = Vec::new();
    for id in ids {
        let window = s
            .platform
            .window(&id, now - Duration::hours(hours), now)
            .await?;
        summaries.extend(summarize(id, &window.readings, q.param));
    }
    Ok(Json(rank_by_mean(summaries)))
}

#[derive(Deserialize)]
struct CompareDevicesQuery {
    param: Parameter,
    hours: Option<i64>,
}

#[derive(Serialize)]
struct DeviceParamSummary {
    device_id: DeviceId,
    device_name: String,
    plot_id: Option<PlotId>,
    parameter: Parameter,
    count: usize,
    mean: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    latest: Option<f32>,
}

fn summarize_device_readings(
    device: DeviceMeta,
    readings: &[SoilReading],
    parameter: Parameter,
) -> DeviceParamSummary {
    let values: Vec<f32> = readings
        .iter()
        .filter(|r| r.is_usable())
        .map(|r| r.value(parameter))
        .filter(|v| v.is_finite())
        .collect();

    let (min, max, sum) = values.iter().copied().fold(
        (f32::INFINITY, f32::NEG_INFINITY, 0.0_f32),
        |(lo, hi, acc), v| (lo.min(v), hi.max(v), acc + v),
    );
    let count = values.len();

    DeviceParamSummary {
        device_id: device.device_id,
        device_name: device.name,
        plot_id: device.plot_id,
        parameter,
        count,
        mean: (count > 0).then(|| sum / count as f32),
        min: (count > 0).then_some(min),
        max: (count > 0).then_some(max),
        latest: values.last().copied(),
    }
}

async fn compare_devices(
    State(s): State<AppState>,
    Query(q): Query<CompareDevicesQuery>,
) -> ApiResult<Vec<DeviceParamSummary>> {
    let hours = clamp_hours(q.hours);
    let now = Utc::now();
    let from = now - Duration::hours(hours);

    let devices = s.platform.list_devices().await?;
    let mut summaries = Vec::with_capacity(devices.len());
    for device in devices {
        let readings = s
            .platform
            .window_for_device(&device.device_id, from, now)
            .await?;
        summaries.push(summarize_device_readings(device, &readings, q.param));
    }

    Ok(Json(summaries))
}

#[derive(Deserialize)]
struct OverviewQuery {
    hours: Option<i64>,
    slots: Option<usize>,
    expected_interval_secs: Option<i64>,
}

#[derive(Serialize)]
struct OverviewResponse {
    hours: i64,
    slots: usize,
    generated_at: DateTime<Utc>,
    plots: Vec<PlotOverview>,
    alerts: Vec<Alert>,
}

async fn overview(
    State(s): State<AppState>,
    Query(q): Query<OverviewQuery>,
) -> ApiResult<OverviewResponse> {
    let hours = clamp_hours(q.hours);
    let slots = q.slots.unwrap_or(DEFAULT_SLOTS).clamp(2, MAX_SLOTS);
    let expected_secs = q
        .expected_interval_secs
        .unwrap_or(DEFAULT_EXPECTED_SECS)
        .max(1);
    let now = Utc::now();
    let w = OverviewWindow {
        from: now - Duration::hours(hours),
        to: now,
        slots,
        expected_secs,
    };

    let mut plots = Vec::new();
    for meta in s.platform.list_plots().await? {
        let window = s.platform.window(&meta.plot_id, w.from, w.to).await?;
        let latest = s.platform.latest(&meta.plot_id).await?;
        plots.push(build_plot_overview(meta, &window.readings, latest, w));
    }

    let filter = AlertFilter {
        dedupe_secs: Some(OVERVIEW_ALERT_COOLDOWN_SECS),
        ..AlertFilter::default()
    };
    let alerts = filter_and_dedupe(&s.platform.all_alerts().await?, &filter)
        .into_iter()
        .take(OVERVIEW_ALERT_LIMIT)
        .collect();

    Ok(Json(OverviewResponse {
        hours,
        slots,
        generated_at: now,
        plots,
        alerts,
    }))
}

fn tokens_match(expected: &str, given: Option<&str>) -> bool {
    let Some(g) = given else {
        return false;
    };
    let (a, b) = (expected.as_bytes(), g.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn check_token(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let Some(expected) = &state.ingest_token else {
        return Ok(());
    };
    let given = headers.get("x-api-key").and_then(|v| v.to_str().ok());
    if tokens_match(expected, given) {
        Ok(())
    } else {
        Err(ContractError::Unauthorized.into())
    }
}

#[derive(Serialize)]
struct IngestResult {
    inserted: bool,
}

fn risk_alert_label(kind: RiskKind) -> &'static str {
    match kind {
        RiskKind::Waterlogging => "Risiko genangan air",
        RiskKind::Dryness => "Risiko kekeringan",
        RiskKind::PhShift => "Risiko pergeseran pH",
        RiskKind::EcAnomaly => "Risiko anomali EC",
    }
}

fn risk_to_alert(
    plot_id: PlotId,
    now: DateTime<Utc>,
    risk: &RiskScore,
    provenance: &Provenance,
    existing: &[Alert],
    cooldown: Duration,
) -> Option<Alert> {
    let (level, status_txt) = match risk.level {
        RiskLevel::Critical => (AlertLevel::Critical, "kritis"),
        RiskLevel::High => (AlertLevel::Warning, "tinggi"),
        RiskLevel::Low | RiskLevel::Medium => return None,
    };
    let pct = (risk.score.clamp(0.0, 1.0) * 100.0).round() as u32;
    let message = format!("{} {} ({}%)", risk_alert_label(risk.kind), status_txt, pct);
    let is_recent_dup = existing.iter().any(|prev| {
        prev.level == level && prev.message == message && (now - prev.ts).abs() < cooldown
    });
    (!is_recent_dup).then(|| Alert {
        plot_id,
        ts: now,
        level,
        message,
        provenance: provenance.clone(),
    })
}

async fn maybe_raise_alerts(state: &AppState, plot_id: PlotId, now: DateTime<Utc>) {
    let Some(analyzer) = state.analyzer.as_ref() else {
        return;
    };
    let Ok(window) = state
        .platform
        .window(&plot_id, now - Duration::hours(2), now)
        .await
    else {
        return;
    };
    let Ok(analysis) = analyzer.analyze(&window).await else {
        return;
    };
    let existing = state
        .platform
        .alerts_for(&plot_id)
        .await
        .unwrap_or_default();
    let cooldown = Duration::seconds(OVERVIEW_ALERT_COOLDOWN_SECS);

    let candidates: Vec<Alert> = analysis
        .risks
        .iter()
        .filter_map(|risk| {
            risk_to_alert(
                plot_id,
                now,
                risk,
                &analysis.provenance,
                &existing,
                cooldown,
            )
        })
        .collect();

    for alert in candidates {
        let _ = state.platform.raise(alert).await;
    }
}

async fn post_reading(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(reading): Json<SoilReading>,
) -> Result<(StatusCode, Json<IngestResult>), ApiError> {
    check_token(&s, &headers)?;
    let plot_id = reading.plot_id;
    let ts = reading.ts;
    let inserted = s.platform.ingest_checked(reading).await?;
    if inserted {
        maybe_raise_alerts(&s, plot_id, ts).await;
    }
    let status = if inserted {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CONFLICT
    };
    Ok((status, Json(IngestResult { inserted })))
}

#[derive(Serialize)]
struct BatchResult {
    received: usize,
    inserted: usize,
    duplicates: usize,
    rejected: usize,
}

async fn post_batch(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(readings): Json<Vec<SoilReading>>,
) -> Result<(StatusCode, Json<BatchResult>), ApiError> {
    check_token(&s, &headers)?;
    if readings.len() > MAX_BATCH_READINGS {
        return Err(bad_request("batch maksimal 5000 pembacaan"));
    }

    let mut result = BatchResult {
        received: readings.len(),
        inserted: 0,
        duplicates: 0,
        rejected: 0,
    };
    let mut latest_by_plot = std::collections::HashMap::<PlotId, DateTime<Utc>>::new();
    for reading in readings {
        let (plot_id, ts) = (reading.plot_id, reading.ts);
        match s.platform.ingest_checked(reading).await {
            Ok(true) => {
                result.inserted += 1;
                latest_by_plot
                    .entry(plot_id)
                    .and_modify(|prev| {
                        if ts > *prev {
                            *prev = ts;
                        }
                    })
                    .or_insert(ts);
            }
            Ok(false) => result.duplicates += 1,
            Err(ContractError::Validation(_)) => result.rejected += 1,
            Err(error) => return Err(error.into()),
        }
    }

    for (plot_id, ts) in latest_by_plot {
        maybe_raise_alerts(&s, plot_id, ts).await;
    }

    Ok((StatusCode::ACCEPTED, Json(result)))
}

#[cfg(test)]
#[path = "tests/api.rs"]
mod tests;
