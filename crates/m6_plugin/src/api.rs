//! HTTP management interface: a JSON API and a browser page for the plugin system.
//!
//! | Method | Path | Action |
//! |---|---|---|
//! | GET | `/plugins` | Management page |
//! | GET | `/api/v1/plugins` | [`Overview`] |
//! | POST | `/api/v1/plugins/scan` | Rescan and load new plugins |
//! | POST | `/api/v1/plugins/run` | Run enabled plugins on sample readings ([`RunRequest`]) |
//! | POST | `/api/v1/plugins/run/stored` | Run enabled plugins on a plot's stored readings ([`StoredRunRequest`]) |
//! | POST | `/api/v1/plugins/{id}/{action}` | `enable`, `disable`, `load`, `unload`, `reload`, `rollback` |
//! | POST | `/api/v1/plugins/{id}/versions/{version}` | Activate and pin a version |
//!
//! The router is self-contained so the orchestrator can merge it into any server. Stored readings
//! come from the [`ReadingSource`] passed to [`router_with_readings`]; without one the stored
//! run answers `503`.

use std::sync::{Arc, RwLock};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use soil_contracts::{
    AnalysisResult, ContractError, GrowthStage, PlantId, PlotId, ReadingSource, ReadingWindow,
    Recommendation,
};

use crate::manager::{Overview, PluginManager};
use crate::version::Version;

const PAGE: &str = include_str!("../web/plugins.html");

/// Manager shared between the platform and the management interface.
pub type SharedManager = Arc<RwLock<PluginManager>>;

/// Default length of a stored-readings window when the request gives no range.
pub const DEFAULT_STORED_HOURS: i64 = 24;
/// Longest stored-readings window accepted, one year.
pub const MAX_STORED_HOURS: i64 = 24 * 366;

/// State shared by the handlers.
#[derive(Clone)]
pub struct PluginApi {
    manager: SharedManager,
    readings: Option<Arc<dyn ReadingSource>>,
}

/// Builds the management router without stored readings.
pub fn router(manager: SharedManager) -> Router {
    router_with_readings(manager, None)
}

/// Builds the management router; `readings` serves `POST /api/v1/plugins/run/stored`.
pub fn router_with_readings(
    manager: SharedManager,
    readings: Option<Arc<dyn ReadingSource>>,
) -> Router {
    Router::new()
        .route("/plugins", get(page))
        .route("/api/v1/plugins", get(overview))
        .route("/api/v1/plugins/scan", post(scan))
        .route("/api/v1/plugins/run", post(run))
        .route("/api/v1/plugins/run/stored", post(run_stored))
        .route("/api/v1/plugins/{id}/{action}", post(action))
        .route("/api/v1/plugins/{id}/versions/{version}", post(activate))
        .with_state(PluginApi { manager, readings })
}

/// API error rendered as `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl From<ContractError> for ApiError {
    fn from(error: ContractError) -> Self {
        let status = match &error {
            ContractError::NotFound(_) => StatusCode::NOT_FOUND,
            ContractError::Validation(_) => StatusCode::BAD_REQUEST,
            ContractError::Unauthorized => StatusCode::FORBIDDEN,
            ContractError::Plugin(_) => StatusCode::CONFLICT,
            ContractError::Storage(_) | ContractError::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        ApiError(status, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

fn poisoned() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "plugin manager lock poisoned".into(),
    )
}

async fn with_manager<T: Send + 'static>(
    manager: SharedManager,
    work: impl FnOnce(&mut PluginManager) -> soil_contracts::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut guard = manager.write().map_err(|_| poisoned())?;
        work(&mut guard).map_err(ApiError::from)
    })
    .await
    .map_err(|error| ApiError(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
}

async fn page() -> Html<&'static str> {
    Html(PAGE)
}

/// Output of `GET /api/v1/plugins`.
#[derive(Debug, Clone, Serialize)]
pub struct ApiOverview {
    /// Plugins, root and rejected manifests.
    #[serde(flatten)]
    pub overview: Overview,
    /// Whether `POST /api/v1/plugins/run/stored` has a reading source.
    pub stored_readings: bool,
}

async fn overview(State(api): State<PluginApi>) -> ApiResult<ApiOverview> {
    let guard = api.manager.read().map_err(|_| poisoned())?;
    Ok(Json(ApiOverview {
        overview: guard.overview(),
        stored_readings: api.readings.is_some(),
    }))
}

async fn scan(State(api): State<PluginApi>) -> ApiResult<serde_json::Value> {
    let report = with_manager(api.manager, |m| m.load_all()).await?;
    Ok(Json(json!(report)))
}

async fn action(
    State(api): State<PluginApi>,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<serde_json::Value> {
    let result = with_manager(
        api.manager,
        move |m| -> soil_contracts::Result<Option<Version>> {
            match action.as_str() {
                "enable" => m.set_enabled(&id, true).map(|_| None),
                "disable" => m.set_enabled(&id, false).map(|_| None),
                "load" => m.load(&id).map(Some),
                "unload" => m.unload(&id).map(|_| None),
                "reload" => m.reload(&id).map(Some),
                "rollback" => m.rollback(&id).map(Some),
                other => Err(ContractError::NotFound(format!("action {other}"))),
            }
        },
    )
    .await?;
    Ok(Json(
        json!({ "ok": true, "version": result.map(|v| v.to_string()) }),
    ))
}

async fn activate(
    State(api): State<PluginApi>,
    Path((id, version)): Path<(String, String)>,
) -> ApiResult<serde_json::Value> {
    let version: Version = version.parse().map_err(ApiError::from)?;
    with_manager(api.manager, move |m| m.upgrade(&id, version)).await?;
    Ok(Json(json!({ "ok": true, "version": version.to_string() })))
}

/// Input of `POST /api/v1/plugins/run`.
#[derive(Debug, Clone, Deserialize)]
pub struct RunRequest {
    /// Readings to analyse.
    pub window: ReadingWindow,
    /// Plant for rule evaluation.
    pub plant: PlantId,
    /// Growth stage for rule evaluation.
    pub stage: GrowthStage,
}

/// Result of one plugin call.
#[derive(Debug, Clone, Serialize)]
pub struct RunOutcome<T> {
    /// Plugin that produced the result.
    pub plugin: String,
    /// Analytics plugin whose result was evaluated, for rule evaluations.
    pub input: Option<String>,
    /// Output on success.
    pub result: Option<T>,
    /// Error on failure.
    pub error: Option<String>,
}

impl<T> RunOutcome<T> {
    fn new(plugin: String, input: Option<String>, result: soil_contracts::Result<T>) -> Self {
        match result {
            Ok(value) => Self {
                plugin,
                input,
                result: Some(value),
                error: None,
            },
            Err(error) => Self {
                plugin,
                input,
                result: None,
                error: Some(error.to_string()),
            },
        }
    }
}

/// Input of `POST /api/v1/plugins/run/stored`.
///
/// The range is `from..to` when both are given; otherwise it ends at `to` (default now) and
/// spans `hours` (default [`DEFAULT_STORED_HOURS`]).
#[derive(Debug, Clone, Deserialize)]
pub struct StoredRunRequest {
    /// Plot whose readings are analysed.
    pub plot_id: PlotId,
    /// Start of the range.
    pub from: Option<DateTime<Utc>>,
    /// End of the range.
    pub to: Option<DateTime<Utc>>,
    /// Length of the range when `from` is not given.
    pub hours: Option<i64>,
    /// Plant for rule evaluation.
    pub plant: PlantId,
    /// Growth stage for rule evaluation.
    pub stage: GrowthStage,
}

impl StoredRunRequest {
    fn range(&self, now: DateTime<Utc>) -> soil_contracts::Result<(DateTime<Utc>, DateTime<Utc>)> {
        let to = self.to.unwrap_or(now);
        let from = match (self.from, self.hours) {
            (Some(from), _) => from,
            (None, Some(hours)) if !(1..=MAX_STORED_HOURS).contains(&hours) => {
                return Err(ContractError::Validation(format!(
                    "hours must be between 1 and {MAX_STORED_HOURS}"
                )))
            }
            (None, hours) => to - Duration::hours(hours.unwrap_or(DEFAULT_STORED_HOURS)),
        };
        if from >= to {
            return Err(ContractError::Validation("from must be before to".into()));
        }
        if to - from > Duration::hours(MAX_STORED_HOURS) {
            return Err(ContractError::Validation(format!(
                "range longer than {MAX_STORED_HOURS} hours"
            )));
        }
        Ok((from, to))
    }
}

/// Where the readings of a run came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunSource {
    /// Readings sent in the request, such as generated test data.
    Sample {
        /// Number of readings.
        readings: usize,
    },
    /// Readings loaded from the platform's storage.
    Stored {
        /// Plot the readings belong to.
        plot_id: PlotId,
        /// Start of the range.
        from: DateTime<Utc>,
        /// End of the range.
        to: DateTime<Utc>,
        /// Number of readings.
        readings: usize,
    },
}

/// Output of `POST /api/v1/plugins/run` and `POST /api/v1/plugins/run/stored`.
#[derive(Debug, Clone, Serialize)]
pub struct RunResponse {
    /// Where the readings came from.
    pub source: RunSource,
    /// One entry per enabled analyzer.
    pub analyses: Vec<RunOutcome<AnalysisResult>>,
    /// One entry per enabled evaluator and successful analysis.
    pub recommendations: Vec<RunOutcome<Recommendation>>,
}

async fn run(
    State(api): State<PluginApi>,
    Json(request): Json<RunRequest>,
) -> ApiResult<RunResponse> {
    let source = RunSource::Sample {
        readings: request.window.readings.len(),
    };
    run_plugins(&api, source, &request.window, &request.plant, request.stage).await
}

async fn run_stored(
    State(api): State<PluginApi>,
    Json(request): Json<StoredRunRequest>,
) -> ApiResult<RunResponse> {
    let readings = api.readings.clone().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "no reading source is attached to the plugin manager".into(),
        )
    })?;
    let (from, to) = request.range(Utc::now())?;
    let window = readings.window(&request.plot_id, from, to).await?;
    if window.readings.is_empty() {
        return Err(ContractError::NotFound(format!(
            "stored readings for plot {} between {from} and {to}",
            request.plot_id
        ))
        .into());
    }
    let source = RunSource::Stored {
        plot_id: request.plot_id,
        from,
        to,
        readings: window.readings.len(),
    };
    run_plugins(&api, source, &window, &request.plant, request.stage).await
}

async fn run_plugins(
    api: &PluginApi,
    source: RunSource,
    window: &ReadingWindow,
    plant: &PlantId,
    stage: GrowthStage,
) -> ApiResult<RunResponse> {
    let (analyzers, evaluators) = {
        let guard = api.manager.read().map_err(|_| poisoned())?;
        (guard.registry().analyzers(), guard.registry().evaluators())
    };

    let mut analyses = Vec::new();
    for analyzer in &analyzers {
        let result = analyzer.analyze(window).await;
        analyses.push(RunOutcome::new(analyzer.meta().id, None, result));
    }

    let mut recommendations = Vec::new();
    for analysis in analyses
        .iter()
        .filter_map(|a| a.result.as_ref().map(|r| (&a.plugin, r)))
    {
        for evaluator in &evaluators {
            let result = evaluator.evaluate(plant, stage, analysis.1).await;
            recommendations.push(RunOutcome::new(
                evaluator.meta().id,
                Some(analysis.0.clone()),
                result,
            ));
        }
    }

    Ok(Json(RunResponse {
        source,
        analyses,
        recommendations,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Dummy, FakeLoader, TempDir};
    use chrono::Duration;
    use soil_contracts::mock::{FakeSensorGenerator, InMemoryReadingStore};
    use soil_contracts::{DeviceId, ReadingSink};
    use std::net::SocketAddr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn spawn(manager: SharedManager) -> SocketAddr {
        serve(router(manager)).await
    }

    async fn serve(app: Router) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        addr
    }

    async fn store_with_readings(plot: PlotId, count: i64) -> Arc<InMemoryReadingStore> {
        let store = Arc::new(InMemoryReadingStore::new());
        let mut generator = FakeSensorGenerator::new(7);
        let device = DeviceId::new();
        let start = Utc::now() - Duration::minutes(count);
        for i in 0..count {
            store
                .ingest(generator.reading(device, plot, start + Duration::minutes(i)))
                .await
                .unwrap();
        }
        store
    }

    fn stored_body(plot: PlotId, extra: serde_json::Value) -> String {
        let mut body = json!({ "plot_id": plot, "plant": "nanas", "stage": "vegetative" });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body.to_string()
    }

    async fn call(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let status = raw[9..12].parse().unwrap();
        let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default().to_string();
        (status, body)
    }

    fn manager(root: &TempDir) -> SharedManager {
        root.write(
            "p.dyn/plugin.toml",
            "id = \"p.dyn\"\nname = \"Dyn\"\nversion = \"1.0.0\"\nkind = \"analytics\"\nrequires_contracts_major = 0\nlibrary = \"fake\"\n",
        );
        let mut manager = PluginManager::new(root.path(), FakeLoader::default()).unwrap();
        manager
            .registry_mut()
            .install(&Dummy::evaluator("p.static"))
            .unwrap();
        Arc::new(RwLock::new(manager))
    }

    #[tokio::test]
    async fn page_and_overview_are_served() {
        let root = TempDir::new("api-page");
        let addr = spawn(manager(&root)).await;

        let (status, body) = call(addr, "GET", "/plugins", "").await;
        assert_eq!(status, 200);
        assert!(body.contains("<html"));

        let (status, body) = call(addr, "POST", "/api/v1/plugins/scan", "").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("p.dyn@1.0.0"));

        let (status, body) = call(addr, "GET", "/api/v1/plugins", "").await;
        assert_eq!(status, 200);
        let overview: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(overview["plugins"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn actions_change_state_and_map_errors() {
        let root = TempDir::new("api-actions");
        let shared = manager(&root);
        let addr = spawn(shared.clone()).await;

        let (status, _) = call(addr, "POST", "/api/v1/plugins/p.static/disable", "").await;
        assert_eq!(status, 200);
        assert!(shared.read().unwrap().registry().evaluators().is_empty());

        let (status, _) = call(addr, "POST", "/api/v1/plugins/nope/enable", "").await;
        assert_eq!(status, 404);
        let (status, _) = call(addr, "POST", "/api/v1/plugins/p.static/explode", "").await;
        assert_eq!(status, 404);
        let (status, _) = call(addr, "POST", "/api/v1/plugins/p.dyn/versions/bad", "").await;
        assert_eq!(status, 400);
        let (status, _) = call(addr, "POST", "/api/v1/plugins/p.dyn/rollback", "").await;
        assert_eq!(status, 409);
    }

    #[tokio::test]
    async fn run_reports_each_plugin() {
        let root = TempDir::new("api-run");
        let shared = manager(&root);
        shared.write().unwrap().load_all().unwrap();
        let addr = spawn(shared).await;
        let body = json!({
            "window": crate::test_support::window(),
            "plant": "nanas",
            "stage": "vegetative",
        })
        .to_string();
        let (status, body) = call(addr, "POST", "/api/v1/plugins/run", &body).await;
        assert_eq!(status, 200, "{body}");
        let response: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(response["analyses"][0]["plugin"], "p.dyn");
        assert!(response["analyses"][0]["error"].is_string());
    }

    #[tokio::test]
    async fn sample_run_is_labelled_as_sample() {
        let root = TempDir::new("api-run-sample");
        let addr = spawn(manager(&root)).await;
        let body = json!({
            "window": crate::test_support::window(),
            "plant": "nanas",
            "stage": "vegetative",
        })
        .to_string();
        let (_, body) = call(addr, "POST", "/api/v1/plugins/run", &body).await;
        let response: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            response["source"],
            json!({ "kind": "sample", "readings": 0 })
        );
    }

    #[tokio::test]
    async fn stored_run_reads_the_plot_window() {
        let root = TempDir::new("api-run-stored");
        let shared = manager(&root);
        shared
            .write()
            .unwrap()
            .registry_mut()
            .install(&Dummy::analyzer("p.analyzer"))
            .unwrap();
        let plot = PlotId::new();
        let store = store_with_readings(plot, 30).await;
        let addr = serve(router_with_readings(shared, Some(store))).await;

        let (status, body) = call(addr, "GET", "/api/v1/plugins", "").await;
        assert_eq!(status, 200);
        let overview: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(overview["stored_readings"], true);

        let request = stored_body(plot, json!({ "hours": 2 }));
        let (status, body) = call(addr, "POST", "/api/v1/plugins/run/stored", &request).await;
        assert_eq!(status, 200, "{body}");
        let response: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(response["source"]["kind"], "stored");
        assert_eq!(response["source"]["plot_id"], json!(plot));
        assert_eq!(response["source"]["readings"], 30);
        assert_eq!(response["analyses"][0]["plugin"], "p.analyzer");
    }

    #[tokio::test]
    async fn stored_run_reports_missing_source_empty_plot_and_bad_range() {
        let root = TempDir::new("api-run-stored-errors");
        let addr = spawn(manager(&root)).await;
        let plot = PlotId::new();
        let (status, _) = call(
            addr,
            "POST",
            "/api/v1/plugins/run/stored",
            &stored_body(plot, json!({})),
        )
        .await;
        assert_eq!(status, 503);

        let root = TempDir::new("api-run-stored-errors-2");
        let store = store_with_readings(plot, 5).await;
        let addr = serve(router_with_readings(manager(&root), Some(store))).await;
        let (status, _) = call(
            addr,
            "POST",
            "/api/v1/plugins/run/stored",
            &stored_body(PlotId::new(), json!({})),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = call(
            addr,
            "POST",
            "/api/v1/plugins/run/stored",
            &stored_body(plot, json!({ "hours": 0 })),
        )
        .await;
        assert_eq!(status, 400);
        let (status, _) = call(
            addr,
            "POST",
            "/api/v1/plugins/run/stored",
            &stored_body(
                plot,
                json!({ "from": "2026-01-02T00:00:00Z", "to": "2026-01-01T00:00:00Z" }),
            ),
        )
        .await;
        assert_eq!(status, 400);
    }
}
