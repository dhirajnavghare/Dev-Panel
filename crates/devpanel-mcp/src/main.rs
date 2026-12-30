use anyhow::{Context, Result};
use devpanel_core::config::{AppPaths, ConfigStore};
use devpanel_core::security::SecretRedactor;
use devpanel_mcp::{DevPanelMcpServer, build_http_router_with_token_file};
use rmcp::{ServiceExt, transport::stdio};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    // Log exclusively to stderr so stdio MCP JSON-RPC frames on stdout remain uncorrupted.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let mut http_mode = false;
    let mut http_port: Option<u16> = None;
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--http" => http_mode = true,
            "--port" => {
                let p = args.next().context("Missing port value after --port")?;
                http_port = Some(p.parse::<u16>().context("Invalid port number")?);
            }
            "--help" | "-h" => {
                eprintln!(
                    "devpanel-mcp - Scoped Model Context Protocol server for DevPanel\n\n\
                     USAGE:\n  \
                       devpanel-mcp                  Start over stdio (default)\n  \
                       devpanel-mcp --http [--port N] Start localhost-only Streamable HTTP server\n\n\
                     ENVIRONMENT:\n  \
                       DEVPANEL_CONFIG_DIR           Override config/socket directory"
                );
                return Ok(());
            }
            other => {
                anyhow::bail!("Unknown argument '{other}'. Run with --help for usage.");
            }
        }
    }

    let paths = AppPaths::resolve().context("Failed to resolve DevPanel paths")?;
    let store = ConfigStore::new(paths.clone());
    let bundle = store.load_all().unwrap_or_default();
    let redactor = Arc::new(SecretRedactor::new());

    if let Ok(token) = store.load_or_create_mcp_token() {
        redactor.register_secret(token);
    }

    if http_mode {
        let port = http_port.unwrap_or(bundle.app.mcp.http_port);
        if port == 0 {
            anyhow::bail!("MCP HTTP port must be between 1 and 65535");
        }
        let bearer_token = store
            .load_or_create_mcp_token()
            .context("Failed to load/create per-install MCP bearer token")?;
        let router = build_http_router_with_token_file(
            paths.socket_path,
            port,
            bearer_token,
            Some(paths.mcp_token_file),
            redactor,
        );
        // SECURITY: Strictly bind to IPv4 loopback only. Never expose MCP on 0.0.0.0.
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("Failed to bind localhost MCP HTTP server on {addr}"))?;
        tracing::info!("devpanel-mcp Streamable HTTP listening strictly on http://{addr}/mcp");
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
    } else {
        let server = DevPanelMcpServer::new(paths.socket_path, redactor);
        let running = server.serve(stdio()).await?;
        running.waiting().await?;
    }

    Ok(())
}
