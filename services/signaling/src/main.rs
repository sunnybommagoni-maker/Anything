use anything_signaling::{start_signaling_server, RateLimitConfig};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let bind = std::env::var("ANYTHING_SIGNALING_BIND").unwrap_or_else(|_| "0.0.0.0:48723".into());
    let (addr, _handle) = start_signaling_server(&bind, RateLimitConfig::default()).await?;
    println!("Anything signaling server running at ws://{addr}");
    tokio::signal::ctrl_c().await?;
    Ok(())
}
