use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use sticky_relay::{build_router, RelayConfig};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "sticky-relay", about = "AgentSticky Cloud VM WebSocket Relay")]
struct Cli {
    /// Address and port to bind
    #[arg(long, env = "STICKY_BIND", default_value = "0.0.0.0:17421")]
    bind: SocketAddr,

    /// Shared fallback token for both agents and Windows desktop client
    #[arg(long, env = "STICKY_TOKEN")]
    token: Option<String>,

    /// Dedicated bearer token for agents calling POST /api/v1/notes
    #[arg(long, env = "STICKY_AGENT_TOKEN")]
    agent_token: Option<String>,

    /// Dedicated token for Windows 11 desktop client connecting to /api/v1/ws
    #[arg(long, env = "STICKY_CLIENT_TOKEN")]
    client_token: Option<String>,

    /// Directory for persistent offline queue spool
    #[arg(long, env = "STICKY_DATA_DIR", default_value = "./data")]
    data_dir: PathBuf,

    /// Maximum unacknowledged notes stored in offline spool
    #[arg(long, env = "STICKY_MAX_QUEUE", default_value_t = 200)]
    max_queue: usize,

    /// Maximum HTTP request body size in MB (for PDF / image uploads)
    #[arg(long, env = "STICKY_MAX_BODY_MB", default_value_t = 25)]
    max_body_mb: usize,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let config = RelayConfig {
        agent_token: cli.agent_token.or_else(|| cli.token.clone()),
        client_token: cli.client_token.or(cli.token),
        data_dir: cli.data_dir,
        max_queue: cli.max_queue,
        max_body_mb: cli.max_body_mb,
    };

    let app = build_router(config)?;
    let listener = tokio::net::TcpListener::bind(cli.bind).await?;
    tracing::info!("sticky-relay listening on http://{}", cli.bind);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down sticky-relay");
}
