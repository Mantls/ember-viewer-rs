//! Run a demo Ember+ provider: `cargo run --example demo_provider [port]` (default 9000).

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(9000);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("Demo Ember+ provider listening on port {port}");
    ember_viewer::demo_provider::Provider::new()
        .serve(listener)
        .await;
    Ok(())
}
