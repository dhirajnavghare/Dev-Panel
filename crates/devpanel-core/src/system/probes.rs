use crate::models::ReadinessProbe;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub healthy: bool,
    pub detail: String,
    pub latency_ms: u64,
}

/// Runs a single non-destructive TCP or HTTP readiness probe check.
pub async fn run_probe_once(probe: &ReadinessProbe) -> ProbeOutcome {
    let started = Instant::now();
    match probe {
        ReadinessProbe::Tcp {
            host,
            port,
            timeout_ms,
            ..
        } => {
            if !is_loopback_host(host) {
                return ProbeOutcome {
                    healthy: false,
                    detail: format!("Refusing non-loopback TCP probe host '{host}'"),
                    latency_ms: 0,
                };
            }
            let addr = format_host_port(host, *port);
            let timeout = Duration::from_millis((*timeout_ms).clamp(100, 15_000));
            match tokio::time::timeout(timeout, TcpStream::connect(&addr)).await {
                Ok(Ok(_stream)) => ProbeOutcome {
                    healthy: true,
                    detail: format!("TCP {addr} reachable"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Ok(Err(e)) => ProbeOutcome {
                    healthy: false,
                    detail: format!("TCP {addr} refused/unreachable: {e}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Err(_) => ProbeOutcome {
                    healthy: false,
                    detail: format!("TCP {addr} timed out after {timeout_ms}ms"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
            }
        }
        ReadinessProbe::Http {
            url,
            expected_status_min,
            expected_status_max,
            timeout_ms,
            ..
        } => {
            let parsed = match url::Url::parse(url) {
                Ok(u) => u,
                Err(e) => {
                    return ProbeOutcome {
                        healthy: false,
                        detail: format!("Invalid HTTP probe URL '{url}': {e}"),
                        latency_ms: 0,
                    };
                }
            };
            if parsed.scheme() != "http" {
                return ProbeOutcome {
                    healthy: false,
                    detail: format!(
                        "Only plain local http:// probe URLs supported directly (got {})",
                        parsed.scheme()
                    ),
                    latency_ms: 0,
                };
            }
            let Some(host) = parsed.host_str() else {
                return ProbeOutcome {
                    healthy: false,
                    detail: "Probe URL missing host".into(),
                    latency_ms: 0,
                };
            };
            if !is_loopback_host(host) {
                return ProbeOutcome {
                    healthy: false,
                    detail: format!("Refusing non-loopback HTTP probe host '{host}'"),
                    latency_ms: 0,
                };
            }
            let port = parsed.port_or_known_default().unwrap_or(80);
            let path = if parsed.query().is_some() {
                format!("{}?{}", parsed.path(), parsed.query().unwrap_or(""))
            } else {
                parsed.path().to_string()
            };
            let addr = format_host_port(host, port);
            let timeout = Duration::from_millis((*timeout_ms).clamp(100, 15_000));

            let res = tokio::time::timeout(timeout, async {
                let mut stream = TcpStream::connect(&addr).await?;
                let req = format!(
                    "GET {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nUser-Agent: DevPanel-Probe/0.1\r\n\r\n",
                    if path.is_empty() { "/" } else { &path }
                );
                stream.write_all(req.as_bytes()).await?;
                let mut buf = [0u8; 256];
                let n = stream.read(&mut buf).await?;
                let first_line = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string();
                Ok::<String, std::io::Error>(first_line)
            })
            .await;

            match res {
                Ok(Ok(status_line)) => {
                    let code = status_line
                        .split_whitespace()
                        .nth(1)
                        .and_then(|s| s.parse::<u16>().ok());
                    match code {
                        Some(c) if c >= *expected_status_min && c <= *expected_status_max => {
                            ProbeOutcome {
                                healthy: true,
                                detail: format!("HTTP {c} from {url}"),
                                latency_ms: started.elapsed().as_millis() as u64,
                            }
                        }
                        Some(c) => ProbeOutcome {
                            healthy: false,
                            detail: format!(
                                "HTTP {c} (expected {expected_status_min}..={expected_status_max})"
                            ),
                            latency_ms: started.elapsed().as_millis() as u64,
                        },
                        None => ProbeOutcome {
                            healthy: false,
                            detail: format!("Malformed HTTP response: {status_line}"),
                            latency_ms: started.elapsed().as_millis() as u64,
                        },
                    }
                }
                Ok(Err(e)) => ProbeOutcome {
                    healthy: false,
                    detail: format!("HTTP probe error for {url}: {e}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Err(_) => ProbeOutcome {
                    healthy: false,
                    detail: format!("HTTP probe timed out after {timeout_ms}ms"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
            }
        }
    }
}

/// Polls a readiness probe until healthy or `max_wait_ms` expires.
pub async fn wait_until_ready(probe: &ReadinessProbe) -> ProbeOutcome {
    let (interval_ms, max_wait_ms) = match probe {
        ReadinessProbe::Tcp {
            interval_ms,
            max_wait_ms,
            ..
        }
        | ReadinessProbe::Http {
            interval_ms,
            max_wait_ms,
            ..
        } => (*interval_ms, *max_wait_ms),
    };
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms.clamp(200, 120_000));
    let interval = Duration::from_millis(interval_ms.clamp(100, 10_000));
    loop {
        let outcome = run_probe_once(probe).await;
        if outcome.healthy || Instant::now() >= deadline {
            return outcome;
        }
        tokio::time::sleep(interval).await;
    }
}

fn is_loopback_host(host: &str) -> bool {
    let clean = host.trim().trim_matches(|c| c == '[' || c == ']');
    clean.eq_ignore_ascii_case("localhost") || clean == "127.0.0.1" || clean == "::1"
}

fn format_host_port(host: &str, port: u16) -> String {
    let clean = host.trim().trim_matches(|c| c == '[' || c == ']');
    if clean.contains(':') {
        format!("[{clean}]:{port}")
    } else {
        format!("{clean}:{port}")
    }
}
