use axum::body::Body;
use devpanel_core::config::AppPaths;
use devpanel_core::ipc::{IpcRequest, send_ipc_request};
use devpanel_core::runtime::{EngineCommand, EngineEvent, spawn_engine};
use devpanel_core::security::SecretRedactor;
use devpanel_mcp::{
    DevPanelMcpServer, HttpSecurityState, build_http_router, is_host_allowed, is_origin_allowed,
    verify_bearer_header,
};
use http::{Request, StatusCode, header};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn exposes_strictly_the_seven_scoped_tools() {
    let srv = DevPanelMcpServer::new(
        PathBuf::from("/tmp/none.sock"),
        Arc::new(SecretRedactor::new()),
    );
    let tools: BTreeSet<String> = srv.exposed_tool_names().into_iter().collect();
    let expected: BTreeSet<String> = [
        "list_projects",
        "list_services",
        "get_service_status",
        "start_service",
        "stop_service",
        "restart_service",
        "read_logs",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(
        tools, expected,
        "MCP tool surface must match strict allowlist"
    );
}

#[test]
fn http_security_checks_bearer_host_and_origin() {
    let token = "a".repeat(64);
    let sec = HttpSecurityState::localhost(39742, token.clone());

    assert!(verify_bearer_header(
        Some(&format!("Bearer {token}")),
        &token
    ));
    assert!(!verify_bearer_header(None, &token));
    assert!(!verify_bearer_header(Some("Bearer wrong"), &token));
    assert!(!verify_bearer_header(Some(&token), &token));

    assert!(is_host_allowed(Some("127.0.0.1:39742"), &sec.allowed_hosts));
    assert!(is_host_allowed(Some("localhost:39742"), &sec.allowed_hosts));
    assert!(!is_host_allowed(
        Some("evil.rebind.example:39742"),
        &sec.allowed_hosts
    ));
    assert!(!is_host_allowed(None, &sec.allowed_hosts));

    assert!(is_origin_allowed(None, &sec.allowed_origins));
    assert!(is_origin_allowed(
        Some("http://127.0.0.1:39742"),
        &sec.allowed_origins
    ));
    assert!(!is_origin_allowed(
        Some("https://evil.example"),
        &sec.allowed_origins
    ));
}

#[tokio::test]
async fn streamable_http_rejects_unauthorized_rebinding_and_foreign_origin() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let (handle, mut rx) = spawn_engine(paths.clone()).unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(EngineEvent::Snapshot(snap))) =
            tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
            && snap.uds_listening
        {
            break;
        }
    }

    // Verify direct UDS connectivity works cleanly.
    let resp = send_ipc_request(&paths.socket_path, &IpcRequest::ListServices)
        .await
        .unwrap();
    assert!(resp.ok);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let token = "b".repeat(64);
    let router = build_http_router(
        paths.socket_path.clone(),
        port,
        token.clone(),
        Arc::new(SecretRedactor::new()),
    );
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // Helper performing raw HTTP/1.1 request over loopback TCP.
    async fn raw_post(port: u16, host: &str, origin: Option<&str>, auth: Option<&str>) -> u16 {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let mut req = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n"
        );
        if let Some(o) = origin {
            req.push_str(&format!("Origin: {o}\r\n"));
        }
        if let Some(a) = auth {
            req.push_str(&format!("Authorization: {a}\r\n"));
        }
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        req.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
        s.write_all(req.as_bytes()).await.unwrap();
        let mut buf = [0u8; 512];
        let n = s.read(&mut buf).await.unwrap();
        let line = String::from_utf8_lossy(&buf[..n]);
        line.split_whitespace()
            .nth(1)
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0)
    }

    // 1. DNS rebinding Host rejected with 403.
    let rebind_code = raw_post(
        port,
        "attacker.example:80",
        None,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(rebind_code, StatusCode::FORBIDDEN.as_u16());

    // 2. Foreign browser Origin rejected with 403.
    let origin_code = raw_post(
        port,
        &format!("127.0.0.1:{port}"),
        Some("https://evil.example"),
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(origin_code, StatusCode::FORBIDDEN.as_u16());

    // 3. Missing/bad bearer token rejected with 401.
    let unauth_code = raw_post(port, &format!("127.0.0.1:{port}"), None, None).await;
    assert_eq!(unauth_code, StatusCode::UNAUTHORIZED.as_u16());

    // 4. Valid bearer + Host passes middleware (not 401/403).
    let ok_code = raw_post(
        port,
        &format!("127.0.0.1:{port}"),
        None,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_ne!(ok_code, StatusCode::UNAUTHORIZED.as_u16());
    assert_ne!(ok_code, StatusCode::FORBIDDEN.as_u16());

    server_task.abort();
    handle.send(EngineCommand::QuitStopAll).unwrap();
    let _ = Request::<Body>::new(Body::empty());
    let _ = header::HOST;
}
