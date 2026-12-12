//! Binary runner untuk menjalankan HTTP listener Modul 2 (`0.0.0.0:8080`).

#[tokio::main]
async fn main() {
    if let Err(err) = m2_gateway::http::serve("0.0.0.0:8080").await {
        eprintln!("Gagal menjalankan m2_http_listener: {err}");
        std::process::exit(1);
    }
}
