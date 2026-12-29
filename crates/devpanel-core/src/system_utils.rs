//! Safe Network, Hosts, Certificate, SSH, and System Utilities (`network_service`).
//!
//! - Public IP lookup is strictly **user-triggered only**.
//! - Hosts editing shows diff + backup preview and never runs silent `sudo`.
//! - Certificate & SSH helpers are read-only on public metadata; **never read or expose
//!   private keys**.

use crate::error::{DevPanelError, Result};
use crate::macos_native::open_in_terminal;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use sysinfo::{Disks, Networks, System};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub mac_address: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostEntry {
    pub ip: String,
    pub hostnames: String,
    pub comment: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshHostAlias {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSummary {
    pub name: String,
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSummary {
    pub os_name: String,
    pub os_version: String,
    pub host_name: String,
    pub cpu_count: usize,
    pub total_memory_bytes: u64,
    pub used_memory_bytes: u64,
    pub total_swap_bytes: u64,
    pub used_swap_bytes: u64,
    pub uptime_seconds: u64,
    pub local_ip: Option<String>,
    pub battery_summary: Option<String>,
    pub disks: Vec<DiskSummary>,
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub login_items: Vec<String>,
}

pub fn collect_system_summary() -> SystemSummary {
    let mut sys = System::new_all();
    sys.refresh_all();
    let disks = Disks::new_with_refreshed_list()
        .iter()
        .map(|d| DiskSummary {
            name: d.name().to_string_lossy().into_owned(),
            mount_point: d.mount_point().to_owned(),
            fs_type: d.file_system().to_string_lossy().into_owned(),
            total_bytes: d.total_space(),
            available_bytes: d.available_space(),
        })
        .collect();
    let interfaces = Networks::new_with_refreshed_list()
        .iter()
        .map(|(name, data)| NetworkInterfaceInfo {
            name: name.clone(),
            rx_bytes: data.total_received(),
            tx_bytes: data.total_transmitted(),
            mac_address: data.mac_address().to_string(),
        })
        .collect();

    SystemSummary {
        os_name: System::name().unwrap_or_else(|| "macOS".into()),
        os_version: System::os_version().unwrap_or_default(),
        host_name: System::host_name().unwrap_or_else(|| "localhost".into()),
        cpu_count: sys.cpus().len(),
        total_memory_bytes: sys.total_memory(),
        used_memory_bytes: sys.used_memory(),
        total_swap_bytes: sys.total_swap(),
        used_swap_bytes: sys.used_swap(),
        uptime_seconds: System::uptime(),
        local_ip: local_ip_address::local_ip().ok().map(|ip| ip.to_string()),
        battery_summary: read_battery_summary(),
        disks,
        interfaces,
        login_items: list_user_launch_agents(),
    }
}

fn read_battery_summary() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .output()
            .ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        txt.lines().nth(1).map(|s| s.trim().to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn list_user_launch_agents() -> Vec<String> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    let dir = base.home_dir().join("Library/LaunchAgents");
    let mut items = Vec::new();
    if let Ok(read) = fs::read_dir(dir) {
        for e in read.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("plist")
                && let Some(n) = p.file_stem().and_then(|s| s.to_str())
            {
                items.push(n.to_string());
            }
        }
    }
    items.sort();
    items
}

pub fn read_dns_config() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("/usr/sbin/scutil").arg("--dns").output()
            && out.status.success()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            return txt.lines().take(60).collect::<Vec<_>>().join("\n");
        }
    }
    fs::read_to_string("/etc/resolv.conf")
        .unwrap_or_else(|_| "DNS configuration unavailable.".into())
}

/// Runs non-privileged user-level DNS cache flush (`dscacheutil -flushcache`).
pub fn flush_user_dns_cache() -> Result<String> {
    let out = Command::new("/usr/bin/dscacheutil")
        .arg("-flushcache")
        .output()?;
    if out.status.success() {
        Ok("User DNS cache flushed via dscacheutil. Note: system mDNSResponder flush requires sudo in Terminal (`sudo killall -HUP mDNSResponder`).".into())
    } else {
        Err(DevPanelError::ExternalTool {
            tool: "dscacheutil".into(),
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }
}

/// Explicit user-triggered TCP reachability check with short timeout.
pub fn check_tcp_connectivity(host: &str, port: u16) -> Result<u128> {
    let addr_str = format!("{}:{}", host.trim(), port);
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| DevPanelError::Validation(format!("Invalid host '{addr_str}': {e}")))?
        .next()
        .ok_or_else(|| DevPanelError::Validation("Host did not resolve".into()))?;
    let start = std::time::Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    Ok(start.elapsed().as_millis())
}

/// Explicit user-triggered public IP check (NEVER called automatically!).
pub fn lookup_public_ip_on_demand() -> Result<String> {
    let out = Command::new("/usr/bin/curl")
        .args(["-fsS", "--max-time", "4", "https://api.ipify.org"])
        .output()?;
    if !out.status.success() {
        return Err(DevPanelError::ExternalTool {
            tool: "curl".into(),
            message: "Unable to query public IP (offline or blocked).".into(),
        });
    }
    let ip = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(ip)
}

pub fn read_hosts_file() -> Vec<HostEntry> {
    let raw = fs::read_to_string("/etc/hosts").unwrap_or_default();
    parse_hosts_text(&raw)
}

pub fn parse_hosts_text(raw: &str) -> Vec<HostEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (enabled, body) = if let Some(rest) = trimmed.strip_prefix('#') {
            (false, rest.trim())
        } else {
            (true, trimmed)
        };
        let (main, comment) = match body.split_once('#') {
            Some((m, c)) => (m.trim(), Some(c.trim().to_string())),
            None => (body, None),
        };
        let mut parts = main.split_whitespace();
        let Some(ip) = parts.next() else {
            continue;
        };
        if !(ip.contains('.') || ip.contains(':')) {
            continue;
        }
        let hosts: Vec<&str> = parts.collect();
        if hosts.is_empty() {
            continue;
        }
        out.push(HostEntry {
            ip: ip.to_string(),
            hostnames: hosts.join(" "),
            comment,
            enabled,
        });
    }
    out
}

pub fn format_hosts_preview(entries: &[HostEntry]) -> String {
    let mut lines = vec![
        "# Preview generated by DevPanel (apply with explicit admin authorization in Terminal):"
            .to_string(),
    ];
    for e in entries {
        let ip = e.ip.trim();
        // Skip invalid IP literals to block newline/line injection.
        if ip.parse::<std::net::IpAddr>().is_err() {
            continue;
        }
        let clean_hosts = e
            .hostnames
            .split_whitespace()
            .filter(|h| !h.chars().any(|c| c.is_control() || c == '#'))
            .collect::<Vec<_>>()
            .join(" ");
        if clean_hosts.is_empty() {
            continue;
        }
        let prefix = if e.enabled { "" } else { "# " };
        let c = e
            .comment
            .as_deref()
            .map(|x| x.replace(['\r', '\n', '\0'], " "))
            .filter(|x| !x.trim().is_empty())
            .map(|x| format!(" # {}", x.trim()))
            .unwrap_or_default();
        lines.push(format!("{prefix}{ip}\t{clean_hosts}{c}"));
    }
    lines.join("\n")
}

/// Inspects public X.509 certificate metadata (PEM/DER). **Refuses private key blocks.**
pub fn inspect_certificate_file(path: &Path) -> Result<String> {
    if !path.is_file() {
        return Err(DevPanelError::Validation(format!(
            "Certificate path is not a regular file: {}",
            path.display()
        )));
    }
    // Bound text scan to 256 KiB to avoid reading huge files into memory.
    use std::io::Read;
    let mut buf = Vec::new();
    let _ = fs::File::open(path)?
        .take(256 * 1024)
        .read_to_end(&mut buf)?;
    let raw = String::from_utf8_lossy(&buf);
    if raw.contains("PRIVATE KEY") {
        return Err(DevPanelError::Security(
            "Refusing to read a file containing private key material.".into(),
        ));
    }
    let out = Command::new("/usr/bin/openssl")
        .args([
            "x509",
            "-in",
            &path.to_string_lossy(),
            "-noout",
            "-subject",
            "-issuer",
            "-dates",
            "-fingerprint",
            "-sha256",
        ])
        .output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(DevPanelError::ExternalTool {
            tool: "openssl".into(),
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }
}

/// Parses `~/.ssh/config` aliases cleanly (never reads private keys).
pub fn list_ssh_aliases() -> Vec<SshHostAlias> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    let path = base.home_dir().join(".ssh/config");
    let raw = fs::read_to_string(path).unwrap_or_default();
    parse_ssh_config(&raw)
}

pub fn parse_ssh_config(raw: &str) -> Vec<SshHostAlias> {
    let mut out = Vec::new();
    let mut current: Option<SshHostAlias> = None;
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut parts = t.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let val = parts.collect::<Vec<_>>().join(" ");
        if key.eq_ignore_ascii_case("Host") {
            if let Some(prev) = current.take() {
                out.push(prev);
            }
            if !val.contains('*') && !val.contains('?') {
                current = Some(SshHostAlias {
                    alias: val,
                    hostname: None,
                    user: None,
                    port: None,
                });
            }
        } else if let Some(ref mut cur) = current {
            if key.eq_ignore_ascii_case("HostName") {
                cur.hostname = Some(val);
            } else if key.eq_ignore_ascii_case("User") {
                cur.user = Some(val);
            } else if key.eq_ignore_ascii_case("Port") {
                cur.port = Some(val);
            }
        }
    }
    if let Some(prev) = current {
        out.push(prev);
    }
    out
}

/// Lists ONLY public key filenames (`*.pub`) in `~/.ssh` — never reads private keys!
pub fn list_ssh_public_keys() -> Vec<String> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    let dir = base.home_dir().join(".ssh");
    let mut out = Vec::new();
    if let Ok(read) = fs::read_dir(dir) {
        for e in read.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".pub") {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

/// Opens a Terminal window in `~/.ssh` (users connect interactively without exposing keys).
pub fn open_ssh_terminal() -> Result<()> {
    let base = directories::BaseDirs::new()
        .ok_or_else(|| DevPanelError::Io(std::io::Error::other("Home directory unavailable")))?;
    open_in_terminal(&base.home_dir().join(".ssh"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_ssh_and_cert_private_key_guard_work() {
        let hosts = parse_hosts_text("127.0.0.1 localhost # local\n# 10.0.0.1 old.local\n");
        assert_eq!(hosts.len(), 2);
        assert!(hosts[0].enabled);
        assert!(!hosts[1].enabled);

        let aliases = parse_ssh_config(
            "Host prod\n  HostName 10.0.0.5\n  User deploy\n  Port 2222\nHost *\n  ServerAliveInterval 60\n",
        );
        assert_eq!(aliases.len(), 1);
        assert_eq!(aliases[0].alias, "prod");
        assert_eq!(aliases[0].user.as_deref(), Some("deploy"));

        let tmp = tempfile::tempdir().unwrap();
        let key_file = tmp.path().join("fake.pem");
        fs::write(
            &key_file,
            "-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----",
        )
        .unwrap();
        assert!(inspect_certificate_file(&key_file).is_err());

        // Hosts preview rejects invalid IP literals and strips newlines/control chars.
        let prev = format_hosts_preview(&[
            HostEntry {
                ip: "127.0.0.1".into(),
                hostnames: "good.local\n1.2.3.4 evil.com".into(),
                comment: Some("ok\n# injected".into()),
                enabled: true,
            },
            HostEntry {
                ip: "not-an-ip".into(),
                hostnames: "bad.local".into(),
                comment: None,
                enabled: true,
            },
        ]);
        assert!(!prev.contains("bad.local"));
        assert!(!prev.contains("\n1.2.3.4"));
        assert!(prev.contains("127.0.0.1\tgood.local 1.2.3.4 evil.com # ok # injected"));
    }
}
