//! The unified server answers `/api/v1/plugins/*` with M6's plugin manager: plugins come from
//! the plugin directory and stored-reading runs read the M3 platform.

use std::net::SocketAddr;
use std::sync::Arc;

use m3_platform::OrmPlatform;
use soil_server::unified_server::build_unified_router;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn call(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let status = raw[9..12].parse().unwrap();
    let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default();
    (status, serde_json::from_str(body).unwrap_or_default())
}

#[tokio::test]
async fn plugin_routes_are_served_by_m6() {
    let dir = std::env::temp_dir().join(format!("soil-server-plugins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("M6_PLUGIN_DIR", &dir);

    let platform = Arc::new(OrmPlatform::open_in_memory().await.unwrap());
    let (app, _) = build_unified_router(platform, None).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (status, overview) = call(addr, "GET", "/api/v1/plugins", "").await;
    assert_eq!(status, 200);
    assert_eq!(overview["root"], dir.display().to_string());
    assert_eq!(overview["root_source"], "environment");
    assert_eq!(overview["stored_readings"], true);
    let plugins = overview["plugins"].as_array().unwrap();
    assert_eq!(plugins.len(), 1, "{plugins:?}");
    assert_eq!(plugins[0]["origin"]["type"], "static");

    let body = serde_json::json!({
        "plot_id": uuid::Uuid::new_v4(),
        "plant": "nanas",
        "stage": "vegetative",
    })
    .to_string();
    let (status, _) = call(addr, "POST", "/api/v1/plugins/run/stored", &body).await;
    assert_eq!(status, 404);

    let _ = std::fs::remove_dir_all(&dir);
}
