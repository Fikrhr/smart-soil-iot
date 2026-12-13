use super::*;
use crate::catalog::InMemoryPlantCatalog;
use crate::knowledge_base::InMemoryRuleRepository;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn spawn(app: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

/// Klien HTTP/1.1 minimal (tanpa dependensi baru): kirim satu permintaan, baca semua balasan.
async fn call(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !body.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).await.unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("status HTTP");
    let body = text.split_once("\r\n\r\n").map_or("", |(_, rest)| rest);
    let json = if body.trim().is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(body).expect("balasan harus JSON")
    };
    (status, json)
}

fn test_router() -> Router {
    router(
        Arc::new(InMemoryPlantCatalog::new()),
        Arc::new(InMemoryRuleRepository::new()),
    )
}

#[tokio::test]
async fn dashboard_is_served_at_root() {
    let addr = spawn(test_router()).await;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("200"));
    assert!(text.contains("Dashboard Pakar"));
}

#[tokio::test]
async fn add_plant_then_list_includes_it() {
    let addr = spawn(test_router()).await;

    let (status, _) = call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"plant_id":"nanas","display_name":"Nanas","applicable_stages":[],"notes":null}"#,
    )
    .await;
    assert_eq!(status, 201);

    let (status, body) = call(addr, "GET", "/api/v1/plants", "").await;
    assert_eq!(status, 200);
    assert_eq!(body[0]["plant_id"], "nanas");
}

#[tokio::test]
async fn add_plant_rejects_duplicate() {
    let addr = spawn(test_router()).await;
    let payload =
        r#"{"plant_id":"nanas","display_name":"Nanas","applicable_stages":[],"notes":null}"#;

    let (status, _) = call(addr, "POST", "/api/v1/plants", payload).await;
    assert_eq!(status, 201);

    let (status, body) = call(addr, "POST", "/api/v1/plants", payload).await;
    assert_eq!(status, 400);
    assert!(body["error"].as_str().unwrap().contains("sudah terdaftar"));
}

#[tokio::test]
async fn assign_plot_then_filter_by_plant_name() {
    let addr = spawn(test_router()).await;

    call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"plant_id":"nanas","display_name":"Nanas","applicable_stages":[],"notes":null}"#,
    )
    .await;

    let (status, assigned) = call(
        addr,
        "POST",
        "/api/v1/plots",
        r#"{"plot_id":null,"plant_id":"nanas"}"#,
    )
    .await;
    assert_eq!(status, 201);
    let plot_id = assigned["plot_id"].as_str().unwrap().to_string();

    let (status, plots) = call(addr, "GET", "/api/v1/plots?plant_id=nanas", "").await;
    assert_eq!(status, 200);
    assert_eq!(plots.as_array().unwrap().len(), 1);
    assert_eq!(plots[0], plot_id);

    let (status, empty) = call(addr, "GET", "/api/v1/plots?plant_id=jagung", "").await;
    assert_eq!(status, 200);
    assert!(empty.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn upsert_rule_via_api_increments_version() {
    let addr = spawn(test_router()).await;
    call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"plant_id":"nanas","display_name":"Nanas","applicable_stages":[],"notes":null}"#,
    )
    .await;

    let rule = r#"{
        "rule_id":"R-NANAS-DRY",
        "plant_id":"nanas",
        "stage":"flowering",
        "risk_kind":"dryness",
        "min_level":"high",
        "action":"Siram nanas 2x sehari",
        "priority":"urgent",
        "rationale":"peka kekeringan saat berbunga"
    }"#;

    let (status, saved) = call(addr, "POST", "/api/v1/rules", rule).await;
    assert_eq!(status, 201);
    assert_eq!(saved["version"], "v1");

    let (status, saved_again) = call(addr, "POST", "/api/v1/rules", rule).await;
    assert_eq!(status, 201);
    assert_eq!(saved_again["version"], "v2");

    let (status, list) = call(addr, "GET", "/api/v1/rules?plant_id=nanas", "").await;
    assert_eq!(status, 200);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["version"], "v2");
}

#[tokio::test]
async fn add_plant_without_id_derives_slug_from_name() {
    let addr = spawn(test_router()).await;

    let (status, plant) = call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"display_name":"Padi Gambut"}"#,
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(plant["plant_id"], "padi-gambut");
    assert_eq!(plant["display_name"], "Padi Gambut");
    assert!(plant["notes"].is_null());

    // Id yang diketik manual ikut dinormalkan agar cocok dengan kunci aturan.
    let (status, plant) = call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"plant_id":"Jagung Manis","display_name":"Jagung"}"#,
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(plant["plant_id"], "jagung-manis");
}

#[tokio::test]
async fn add_plant_rejects_blank_name() {
    let addr = spawn(test_router()).await;
    let (status, body) = call(addr, "POST", "/api/v1/plants", r#"{"display_name":"   "}"#).await;
    assert_eq!(status, 400);
    assert!(body["error"].as_str().unwrap().contains("nama tanaman"));
}

#[tokio::test]
async fn rule_without_id_gets_unique_generated_ids_and_optional_rationale() {
    let addr = spawn(test_router()).await;
    call(
        addr,
        "POST",
        "/api/v1/plants",
        r#"{"display_name":"Nanas"}"#,
    )
    .await;

    let rule = r#"{
        "plant_id":"nanas",
        "risk_kind":"dryness",
        "min_level":"high",
        "action":"Siram nanas 2x sehari",
        "priority":"urgent"
    }"#;

    let (status, first) = call(addr, "POST", "/api/v1/rules", rule).await;
    assert_eq!(status, 201);
    assert_eq!(first["rule_id"], "R-NANAS-DRY-1");
    assert_eq!(first["version"], "v1");
    assert_eq!(first["rationale"], "");

    // Aturan baru dengan jenis risiko yang sama tidak boleh menimpa yang pertama.
    let (status, second) = call(addr, "POST", "/api/v1/rules", rule).await;
    assert_eq!(status, 201);
    assert_eq!(second["rule_id"], "R-NANAS-DRY-2");
    assert_eq!(second["version"], "v1");

    let (_, list) = call(addr, "GET", "/api/v1/rules?plant_id=nanas", "").await;
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn rule_for_unregistered_plant_is_rejected() {
    let addr = spawn(test_router()).await;
    let (status, body) = call(
        addr,
        "POST",
        "/api/v1/rules",
        r#"{"plant_id":"jagung","risk_kind":"dryness","min_level":"high",
            "action":"Siram","priority":"normal"}"#,
    )
    .await;
    assert_eq!(status, 404);
    assert!(body["error"].as_str().unwrap().contains("belum terdaftar"));
}
