use axum::{
    Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use devpanel_core::ipc::{IpcRequest, send_ipc_request};
use devpanel_core::models::LogStream;
use devpanel_core::security::SecretRedactor;
use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use subtle::ConstantTimeEq;

/// Strictly scoped MCP server exposing ONLY the 7 permitted DevPanel tools.
///
/// SECURITY: Never exposes arbitrary shell execution, filesystem writes, secret reading,
/// or process termination outside DevPanel's supervised service registry.
#[derive(Clone)]
pub struct DevPanelMcpServer {
    socket_path: PathBuf,
    redactor: Arc<SecretRedactor>,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ServiceIdArgs {
    #[schemars(description = "Stable DevPanel service identifier returned by list_services")]
    pub service_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadLogsArgs {
    #[schemars(
        description = "Optional service identifier; omit to read merged logs across services"
    )]
    pub service_id: Option<String>,
    #[schemars(description = "Maximum number of log lines to return (1..=500, default 100)")]
    pub limit: Option<usize>,
    #[schemars(description = "Number of newest matching lines to skip for pagination")]
    pub offset: Option<usize>,
    #[schemars(description = "Optional stream filter: stdout, stderr, or system")]
    pub stream: Option<String>,
    #[schemars(description = "Optional case-insensitive substring search filter")]
    pub search: Option<String>,
}

impl DevPanelMcpServer {
    pub fn new(socket_path: PathBuf, redactor: Arc<SecretRedactor>) -> Self {
        Self {
            socket_path,
            redactor,
            tool_router: Self::tool_router(),
        }
    }

    /// Returns the exact allowlisted tool names exposed by DevPanel MCP.
    pub fn exposed_tool_names(&self) -> Vec<String> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect()
    }

    async fn call_ipc(&self, req: IpcRequest) -> Result<CallToolResult, McpError> {
        let resp = send_ipc_request(&self.socket_path, &req)
            .await
            .map_err(|e| McpError::internal_error(self.redactor.redact(&e.to_string()), None))?;

        if !resp.ok {
            let msg = resp
                .error
                .unwrap_or_else(|| "DevPanel IPC request failed".into());
            return Err(McpError::invalid_params(self.redactor.redact(&msg), None));
        }
        let body = serde_json::to_string_pretty(&resp.data.unwrap_or(serde_json::Value::Null))
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let redacted = self.redactor.redact(&body);
        Ok(CallToolResult::success(vec![ContentBlock::text(redacted)]))
    }
}

#[tool_router]
impl DevPanelMcpServer {
    #[tool(description = "List all registered DevPanel projects and their detected stacks.")]
    async fn list_projects(&self) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::ListProjects).await
    }

    #[tool(
        description = "List all configured project services, approval status, ports, and live status."
    )]
    async fn list_services(&self) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::ListServices).await
    }

    #[tool(
        description = "Get live lifecycle, PID, CPU/RSS metrics, and health probe status for a service."
    )]
    async fn get_service_status(
        &self,
        Parameters(ServiceIdArgs { service_id }): Parameters<ServiceIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::GetServiceStatus { service_id })
            .await
    }

    #[tool(description = "Start a registered and user-approved DevPanel service by service_id.")]
    async fn start_service(
        &self,
        Parameters(ServiceIdArgs { service_id }): Parameters<ServiceIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::StartService { service_id }).await
    }

    #[tool(description = "Gracefully stop a running DevPanel service by service_id.")]
    async fn stop_service(
        &self,
        Parameters(ServiceIdArgs { service_id }): Parameters<ServiceIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::StopService { service_id }).await
    }

    #[tool(description = "Restart a registered DevPanel service by service_id.")]
    async fn restart_service(
        &self,
        Parameters(ServiceIdArgs { service_id }): Parameters<ServiceIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.call_ipc(IpcRequest::RestartService { service_id })
            .await
    }

    #[tool(
        description = "Read bounded (max 500 lines), secret-redacted logs for one service or merged across services."
    )]
    async fn read_logs(
        &self,
        Parameters(args): Parameters<ReadLogsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let stream = match args
            .stream
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("stdout") => Some(LogStream::Stdout),
            Some("stderr") => Some(LogStream::Stderr),
            Some("system") => Some(LogStream::System),
            Some(other) => {
                return Err(McpError::invalid_params(
                    format!("Invalid stream '{other}'; expected stdout, stderr, or system"),
                    None,
                ));
            }
            None => None,
        };
        let limit = Some(args.limit.unwrap_or(100).clamp(1, 500));
        self.call_ipc(IpcRequest::ReadLogs {
            service_id: args.service_id,
            limit,
            offset: args.offset,
            stream,
            search: args.search,
        })
        .await
    }
}

#[tool_handler]
impl ServerHandler for DevPanelMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut cfg = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        cfg.server_info = Implementation::new("devpanel-mcp", env!("CARGO_PKG_VERSION"));
        cfg.instructions = Some(
            "Strictly scoped DevPanel MCP server. Only registered project services can be inspected, controlled, or have bounded secret-redacted logs read. Arbitrary shell execution is intentionally unavailable.".into(),
        );
        cfg
    }
}

/// Security state enforcing constant-time bearer auth, `Host` allowlisting, and `Origin`
/// validation (DNS rebinding protection) for optional localhost-only Streamable HTTP.
#[derive(Clone)]
pub struct HttpSecurityState {
    pub bearer_token: String,
    pub token_file: Option<PathBuf>,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
}

impl HttpSecurityState {
    pub fn localhost(port: u16, bearer_token: String) -> Self {
        Self {
            bearer_token,
            token_file: None,
            allowed_hosts: vec![
                format!("127.0.0.1:{port}"),
                format!("localhost:{port}"),
                format!("[::1]:{port}"),
            ],
            allowed_origins: vec![
                format!("http://127.0.0.1:{port}"),
                format!("http://localhost:{port}"),
                format!("http://[::1]:{port}"),
            ],
        }
    }

    pub fn current_bearer_token(&self) -> String {
        if let Some(ref tf) = self.token_file
            && let Ok(raw) = std::fs::read_to_string(tf)
        {
            let trimmed = raw.trim().to_string();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
        self.bearer_token.clone()
    }
}

/// Constant-time bearer token check preventing timing side-channels.
pub fn verify_bearer_header(header_val: Option<&str>, expected_token: &str) -> bool {
    let Some(raw) = header_val else {
        return false;
    };
    let Some(provided) = raw.strip_prefix("Bearer ").map(str::trim) else {
        return false;
    };
    let a = provided.as_bytes();
    let b = expected_token.as_bytes();
    if a.len() != b.len() || b.is_empty() {
        return false;
    }
    bool::from(a.ct_eq(b))
}

/// Validates HTTP `Host` header against loopback allowlist to block DNS rebinding attacks.
pub fn is_host_allowed(host: Option<&str>, allowed_hosts: &[String]) -> bool {
    let Some(h) = host else {
        return false;
    };
    let normalized = h.trim().to_ascii_lowercase();
    allowed_hosts
        .iter()
        .any(|allowed| normalized == allowed.to_ascii_lowercase())
}

/// Validates optional HTTP `Origin` header (non-browser CLI clients may omit it; browser origins
/// must strictly match localhost allowlist).
pub fn is_origin_allowed(origin: Option<&str>, allowed_origins: &[String]) -> bool {
    let Some(o) = origin else {
        return true;
    };
    let normalized = o.trim().trim_end_matches('/').to_ascii_lowercase();
    allowed_origins
        .iter()
        .any(|allowed| normalized == allowed.to_ascii_lowercase())
}

async fn security_middleware(
    State(sec): State<HttpSecurityState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok());
    if !is_host_allowed(host, &sec.allowed_hosts) {
        return (
            StatusCode::FORBIDDEN,
            "Forbidden: Host header failed localhost DNS rebinding check",
        )
            .into_response();
    }

    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if !is_origin_allowed(origin, &sec.allowed_origins) {
        return (
            StatusCode::FORBIDDEN,
            "Forbidden: Origin header not allowed",
        )
            .into_response();
    }

    let auth = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let expected = sec.current_bearer_token();
    if !verify_bearer_header(auth, &expected) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer realm=\"DevPanel MCP\"")],
            "Unauthorized: valid per-install bearer token required",
        )
            .into_response();
    }

    next.run(req).await
}

/// Builds the localhost-only Streamable HTTP axum Router with all security layers enabled.
pub fn build_http_router(
    socket_path: PathBuf,
    port: u16,
    bearer_token: String,
    redactor: Arc<SecretRedactor>,
) -> Router {
    build_http_router_with_token_file(socket_path, port, bearer_token, None, redactor)
}

/// Builds the localhost-only Streamable HTTP axum Router, reloading rotated bearer tokens
/// dynamically from `token_file` whenever present.
pub fn build_http_router_with_token_file(
    socket_path: PathBuf,
    port: u16,
    bearer_token: String,
    token_file: Option<PathBuf>,
    redactor: Arc<SecretRedactor>,
) -> Router {
    let mut sec = HttpSecurityState::localhost(port, bearer_token);
    sec.token_file = token_file;
    let mut cfg = StreamableHttpServerConfig::default();
    cfg.allowed_origins = sec.allowed_origins.clone();

    let sock_for_factory = socket_path.clone();
    let red_for_factory = redactor.clone();
    let service = StreamableHttpService::new(
        move || {
            Ok(DevPanelMcpServer::new(
                sock_for_factory.clone(),
                red_for_factory.clone(),
            ))
        },
        LocalSessionManager::default().into(),
        cfg,
    );

    Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(sec, security_middleware))
}
