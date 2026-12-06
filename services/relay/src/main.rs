use anything_relay::{start_relay_server, RelayConfig};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let bind = std::env::var("ANYTHING_RELAY_BIND").unwrap_or_else(|_| "0.0.0.0:48722".into());
    let (addr, _handle) = start_relay_server(&bind, RelayConfig::default()).await?;
    println!("Anything encrypted-tunnel relay running at ws://{addr}");
    tokio::signal::ctrl_c().await?;
    Ok(())
}
