use crate::error::{DevPanelError, Result};
use crate::models::{ProcessIdentity, ServiceConfig};
use crate::process::platform::{
    capture_process_identity, get_process_comm, list_all_pids, verify_ownership,
};
use nix::sys::signal::Signal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpFamily {
    Ipv4,
    Ipv6,
    DualStack,
}

impl IpFamily {
    pub fn display_label(&self) -> &str {
        match self {
            IpFamily::Ipv4 => "IPv4",
            IpFamily::Ipv6 => "IPv6",
            IpFamily::DualStack => "Dual-Stack",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportProto {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortListener {
    pub port: u16,
    pub proto: TransportProto,
    pub bind_addr: String,
    pub ip_family: IpFamily,
    pub pid: u32,
    pub uid: Option<u32>,
    pub process_name: String,
    pub identity: Option<ProcessIdentity>,
    pub is_managed: bool,
    pub managed_service_id: Option<String>,
    pub managed_service_name: Option<String>,
    pub is_external: bool,
    pub is_owned_by_current_user: bool,
    pub conflicts_with_service_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortAvailability {
    pub port: u16,
    pub ipv4_loopback_free: bool,
    pub ipv6_loopback_free: bool,
    pub ipv4_any_free: bool,
    pub listeners: Vec<PortListener>,
    pub available: bool,
    pub suggested_free_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ConflictResolution {
    SwitchPort {
        service_id: String,
        new_port: u16,
    },
    StopOwnedProcess {
        identity: ProcessIdentity,
        port: u16,
    },
}

/// Discovers active listening TCP/UDP ports natively on macOS using `libproc`
/// (`PROC_PIDLISTFDS` + `PROC_PIDFDSOCKETINFO`).
///
/// Correctly identifies IPv4, IPv6, and dual-stack listeners, correlates them with
/// DevPanel-managed services, marks external processes clearly, and never escalates
/// with `sudo`.
pub fn discover_listening_ports(
    managed_services: &[ServiceConfig],
    managed_pids: &BTreeMap<String, ProcessIdentity>,
) -> Vec<PortListener> {
    let my_uid = nix::unistd::geteuid().as_raw();
    let mut pid_to_svc: BTreeMap<u32, (&str, &str)> = BTreeMap::new();
    for svc in managed_services {
        if let Some(ident) = managed_pids.get(&svc.id) {
            pid_to_svc.insert(ident.pid, (svc.id.as_str(), svc.name.as_str()));
            for desc_pid in crate::process::platform::collect_descendant_pids(ident.pid) {
                pid_to_svc.insert(desc_pid, (svc.id.as_str(), svc.name.as_str()));
            }
        }
    }

    let mut listeners = scan_ports_libproc(my_uid);

    // Supplement with non-privileged `lsof` read-only scan ONLY if libproc found very few sockets
    // (for example inside restricted containers or partial foreign-process visibility).
    if listeners.is_empty() {
        listeners = scan_ports_lsof_fallback(my_uid);
    }

    // Detect dual-stack: if a single PID listens on both IPv4 and IPv6 on the same port,
    // or listens on `::` (`IN6ADDR_ANY`) with no separate IPv4 listener conflict.
    let mut pid_port_families: BTreeMap<(u32, u16, bool), HashSet<IpFamily>> = BTreeMap::new();
    for l in &listeners {
        let is_tcp = matches!(l.proto, TransportProto::Tcp);
        pid_port_families
            .entry((l.pid, l.port, is_tcp))
            .or_default()
            .insert(l.ip_family);
    }
    for l in &mut listeners {
        let is_tcp = matches!(l.proto, TransportProto::Tcp);
        let has_both = pid_port_families
            .get(&(l.pid, l.port, is_tcp))
            .is_some_and(|fams| fams.contains(&IpFamily::Ipv4) && fams.contains(&IpFamily::Ipv6));
        if has_both || (l.ip_family == IpFamily::Ipv6 && l.bind_addr == "::") {
            l.ip_family = IpFamily::DualStack;
        }
    }

    // Correlate with DevPanel-managed services and port conflicts.
    for l in &mut listeners {
        if let Some((sid, sname)) = pid_to_svc.get(&l.pid) {
            l.is_managed = true;
            l.is_external = false;
            l.managed_service_id = Some((*sid).to_string());
            l.managed_service_name = Some((*sname).to_string());
        } else {
            l.is_managed = false;
            l.is_external = true;
            if let Some(svc) = managed_services.iter().find(|s| s.port == Some(l.port)) {
                l.conflicts_with_service_id = Some(svc.id.clone());
            }
        }
    }

    // Deduplicate identical `(proto, port, pid, bind_addr)` tuples.
    let mut seen = HashSet::new();
    listeners.retain(|l| seen.insert((l.proto as u8, l.port, l.pid, l.bind_addr.clone())));
    listeners.sort_by_key(|l| (l.port, l.pid, l.bind_addr.clone()));
    listeners
}

#[cfg(target_os = "macos")]
fn scan_ports_libproc(my_uid: u32) -> Vec<PortListener> {
    use libproc::libproc::bsd_info::BSDInfo;
    use libproc::libproc::file_info::{ListFDs, ProcFDType, pidfdinfo};
    use libproc::libproc::net_info::{SocketFDInfo, SocketInfoKind, TcpSIState};
    use libproc::libproc::proc_pid::{listpidinfo, pidinfo};

    const INI_IPV4: u8 = 0x1;
    const INI_IPV6: u8 = 0x2;
    const IPPROTO_TCP: i32 = libc::IPPROTO_TCP;
    const IPPROTO_UDP: i32 = libc::IPPROTO_UDP;

    let mut out = Vec::new();
    for pid in list_all_pids() {
        let Ok(pid_i32) = i32::try_from(pid) else {
            continue;
        };
        let Ok(bsd) = pidinfo::<BSDInfo>(pid_i32, 0) else {
            continue;
        };
        let nfiles = (bsd.pbi_nfiles as usize).clamp(64, 8_192);
        let Ok(fds) = listpidinfo::<ListFDs>(pid_i32, nfiles) else {
            continue;
        };

        let comm = get_process_comm(pid).unwrap_or_else(|| format!("pid-{pid}"));
        let identity = Some(ProcessIdentity {
            pid,
            pgid: bsd.pbi_pgid,
            uid: bsd.pbi_uid,
            start_time_sec: bsd.pbi_start_tvsec,
            start_time_usec: bsd.pbi_start_tvusec,
        });

        for fd in fds {
            if !matches!(ProcFDType::from(fd.proc_fdtype), ProcFDType::Socket) {
                continue;
            }
            let Ok(sock) = pidfdinfo::<SocketFDInfo>(pid_i32, fd.proc_fd) else {
                continue;
            };
            let kind = SocketInfoKind::from(sock.psi.soi_kind);
            let (proto, in_info) = match kind {
                SocketInfoKind::Tcp => {
                    // SAFETY: `soi_kind == SocketInfoKind::Tcp` guarantees `pri_tcp` is active.
                    let tcp = unsafe { sock.psi.soi_proto.pri_tcp };
                    if !matches!(TcpSIState::from(tcp.tcpsi_state), TcpSIState::Listen) {
                        continue;
                    }
                    (TransportProto::Tcp, tcp.tcpsi_ini)
                }
                SocketInfoKind::In if sock.psi.soi_protocol == IPPROTO_UDP => {
                    // SAFETY: `soi_kind == SocketInfoKind::In` guarantees `pri_in` is active.
                    let udp = unsafe { sock.psi.soi_proto.pri_in };
                    (TransportProto::Udp, udp)
                }
                SocketInfoKind::In if sock.psi.soi_protocol == IPPROTO_TCP => continue,
                _ => continue,
            };

            let port = u16::from_be((in_info.insi_lport & 0xffff) as u16);
            if port == 0 {
                continue;
            }

            let vflag = in_info.insi_vflag;
            let (bind_addr, ip_family) = if vflag & INI_IPV6 != 0 {
                // SAFETY: `INI_IPV6` flag indicates `ina_6` holds the local IPv6 address.
                let raw = unsafe { in_info.insi_laddr.ina_6 };
                let addr = Ipv6Addr::from(raw.s6_addr);
                let fam = if (vflag & INI_IPV4) != 0 {
                    IpFamily::DualStack
                } else {
                    IpFamily::Ipv6
                };
                (addr.to_string(), fam)
            } else if vflag & INI_IPV4 != 0 {
                // SAFETY: `INI_IPV4` flag indicates `ina_46.i46a_addr4` holds the local IPv4 address.
                let raw = unsafe { in_info.insi_laddr.ina_46.i46a_addr4 };
                let addr = Ipv4Addr::from(u32::from_be(raw.s_addr));
                (addr.to_string(), IpFamily::Ipv4)
            } else {
                ("0.0.0.0".to_string(), IpFamily::Ipv4)
            };

            out.push(PortListener {
                port,
                proto,
                bind_addr,
                ip_family,
                pid,
                uid: Some(bsd.pbi_uid),
                process_name: comm.clone(),
                identity,
                is_managed: false,
                managed_service_id: None,
                managed_service_name: None,
                is_external: true,
                is_owned_by_current_user: bsd.pbi_uid == my_uid,
                conflicts_with_service_id: None,
            });
        }
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn scan_ports_libproc(_my_uid: u32) -> Vec<PortListener> {
    Vec::new()
}

fn scan_ports_lsof_fallback(my_uid: u32) -> Vec<PortListener> {
    let Ok(out) = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pcnTu"])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut results = Vec::new();
    let mut cur_pid = 0u32;
    let mut cur_name = String::new();
    let mut cur_uid: Option<u32> = None;

    for line in text.lines() {
        let mut chars = line.chars();
        let Some(tag) = chars.next() else {
            continue;
        };
        let val = chars.as_str();
        match tag {
            'p' => {
                cur_pid = val.parse::<u32>().unwrap_or(0);
                cur_name.clear();
                cur_uid = None;
            }
            'c' => cur_name = val.to_string(),
            'u' => cur_uid = val.parse::<u32>().ok(),
            'n' if cur_pid > 0 => {
                if let Some((host_part, port_part)) = val.rsplit_once(':')
                    && let Ok(port) = port_part.parse::<u16>()
                {
                    let clean_host = host_part.trim_matches(|c| c == '[' || c == ']');
                    let (bind_addr, ip_family) = if clean_host == "*" {
                        ("*".to_string(), IpFamily::DualStack)
                    } else if clean_host.contains(':') {
                        (clean_host.to_string(), IpFamily::Ipv6)
                    } else {
                        (clean_host.to_string(), IpFamily::Ipv4)
                    };
                    let ident = capture_process_identity(cur_pid);
                    let uid = cur_uid.or_else(|| ident.map(|i| i.uid));
                    results.push(PortListener {
                        port,
                        proto: TransportProto::Tcp,
                        bind_addr,
                        ip_family,
                        pid: cur_pid,
                        uid,
                        process_name: if cur_name.is_empty() {
                            get_process_comm(cur_pid).unwrap_or_else(|| format!("pid-{cur_pid}"))
                        } else {
                            cur_name.clone()
                        },
                        identity: ident,
                        is_managed: false,
                        managed_service_id: None,
                        managed_service_name: None,
                        is_external: true,
                        is_owned_by_current_user: uid == Some(my_uid),
                        conflicts_with_service_id: None,
                    });
                }
            }
            _ => {}
        }
    }
    results
}

/// Non-destructive check whether a TCP port is free on IPv4 loopback, IPv6 loopback, and `0.0.0.0`.
pub fn check_port_availability(
    port: u16,
    managed_services: &[ServiceConfig],
    managed_pids: &BTreeMap<String, ProcessIdentity>,
) -> PortAvailability {
    let ipv4_loopback_free =
        TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).is_ok();
    let ipv6_loopback_free =
        TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port)).is_ok();
    let ipv4_any_free =
        TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)).is_ok();

    let all_listeners = discover_listening_ports(managed_services, managed_pids);
    let listeners: Vec<PortListener> = all_listeners
        .into_iter()
        .filter(|l| l.port == port && matches!(l.proto, TransportProto::Tcp))
        .collect();

    let available =
        ipv4_loopback_free && ipv6_loopback_free && ipv4_any_free && listeners.is_empty();
    let suggested_free_port = if available {
        None
    } else {
        find_next_free_port(port.saturating_add(1), 200)
    };

    PortAvailability {
        port,
        ipv4_loopback_free,
        ipv6_loopback_free,
        ipv4_any_free,
        listeners,
        available,
        suggested_free_port,
    }
}

/// Finds the next available non-privileged TCP port starting from `start_port`.
pub fn find_next_free_port(start_port: u16, max_scan: u16) -> Option<u16> {
    find_next_free_port_avoiding(start_port, max_scan, &std::collections::BTreeSet::new())
}

/// Finds the next available non-privileged TCP port starting from `start_port`, skipping any
/// ports already reserved by sibling services launching in the same batch.
pub fn find_next_free_port_avoiding(
    start_port: u16,
    max_scan: u16,
    avoid: &std::collections::BTreeSet<u16>,
) -> Option<u16> {
    let start = start_port.max(1024);
    for offset in 0..max_scan {
        let candidate = start.checked_add(offset)?;
        if avoid.contains(&candidate) {
            continue;
        }
        let v4_loop =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), candidate)).is_ok();
        let v6_loop =
            TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), candidate)).is_ok();
        let v4_any = TcpListener::bind(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            candidate,
        ))
        .is_ok();
        if v4_loop && v6_loop && v4_any {
            return Some(candidate);
        }
    }
    None
}

/// Runtime-only port reassignment plan (never mutates saved `projects.toml` or approval hashes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicPortPlan {
    pub original_port: Option<u16>,
    pub new_port: u16,
    pub modified_args: Vec<String>,
    pub extra_env: BTreeMap<String, String>,
    pub active_url: String,
}

/// Returns `false` for stacks whose ports are owned by external container specs
/// (e.g., Docker Compose YAML mappings) and cannot be safely overridden via CLI/env alone.
pub fn supports_dynamic_port(svc: &ServiceConfig) -> bool {
    !matches!(svc.stack, Some(crate::models::StackKind::DockerCompose))
}

/// Builds a stack-accurate runtime port override using each framework's official CLI flag
/// and environment variable (without modifying project files or saved approvals).
pub fn build_dynamic_port_plan(svc: &ServiceConfig, new_port: u16) -> DynamicPortPlan {
    use crate::models::StackKind;

    let mut args = svc.args.clone();
    let mut env = BTreeMap::new();
    let port_str = new_port.to_string();
    let is_npm = std::path::Path::new(&svc.command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&svc.command)
        == "npm";

    match svc.stack.as_ref() {
        Some(StackKind::NextJs) => {
            env.insert("PORT".into(), port_str.clone());
            if is_npm && !args.iter().any(|a| a == "--") {
                args.push("--".into());
            }
            replace_or_push_port_flag(&mut args, "-p", &port_str);
        }
        Some(StackKind::Vite) => {
            env.insert("PORT".into(), port_str.clone());
            if is_npm && !args.iter().any(|a| a == "--") {
                args.push("--".into());
            }
            replace_or_push_port_flag(&mut args, "--port", &port_str);
            if !args.iter().any(|a| a == "--strictPort") {
                args.push("--strictPort".into());
            }
        }
        Some(StackKind::Expo) => {
            env.insert("PORT".into(), port_str.clone());
            env.insert("RCT_METRO_PORT".into(), port_str.clone());
            if is_npm && !args.iter().any(|a| a == "--") {
                args.push("--".into());
            }
            replace_or_push_port_flag(&mut args, "--port", &port_str);
        }
        Some(StackKind::ReactNative) => {
            env.insert("RCT_METRO_PORT".into(), port_str.clone());
            if is_npm && !args.iter().any(|a| a == "--") {
                args.push("--".into());
            }
            replace_or_push_port_flag(&mut args, "--port", &port_str);
        }
        Some(StackKind::Laravel) => {
            if args.iter().any(|a| a == "reverb:start") {
                env.insert("REVERB_SERVER_PORT".into(), port_str.clone());
            } else {
                env.insert("SERVER_PORT".into(), port_str.clone());
            }
            replace_or_push_eq_flag(&mut args, "--port=", &port_str);
        }
        Some(StackKind::PhpBuiltin) => {
            for i in 0..args.len().saturating_sub(1) {
                if args[i] == "-S" {
                    let host = args[i + 1]
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or("127.0.0.1");
                    args[i + 1] = format!("{host}:{new_port}");
                }
            }
        }
        Some(StackKind::SpringBoot) => {
            // Official Spring Boot relaxed binding handles SERVER_PORT cleanly across Maven & Gradle.
            env.insert("SERVER_PORT".into(), port_str.clone());
            let mut replaced = false;
            for arg in &mut args {
                if arg.starts_with("--server.port=") {
                    *arg = format!("--server.port={new_port}");
                    replaced = true;
                } else if let Some(rest) = arg.strip_prefix("-Dspring-boot.run.arguments=") {
                    if rest.contains("--server.port=") {
                        *arg = format!(
                            "-Dspring-boot.run.arguments={}",
                            replace_inline_port(rest, "--server.port=", new_port)
                        );
                    } else {
                        *arg =
                            format!("-Dspring-boot.run.arguments={rest} --server.port={new_port}");
                    }
                    replaced = true;
                } else if let Some(rest) = arg.strip_prefix("--args=") {
                    if rest.contains("--server.port=") {
                        *arg = format!(
                            "--args={}",
                            replace_inline_port(rest, "--server.port=", new_port)
                        );
                    } else {
                        *arg = format!("--args={rest} --server.port={new_port}");
                    }
                    replaced = true;
                }
            }
            if !replaced {
                if svc.command.contains("mvn") {
                    args.push(format!(
                        "-Dspring-boot.run.arguments=--server.port={new_port}"
                    ));
                } else if svc.command.contains("gradle") {
                    args.push(format!("--args=--server.port={new_port}"));
                }
            }
        }
        Some(StackKind::RustCargo | StackKind::RustCargoWatch) => {
            env.insert("PORT".into(), port_str.clone());
            env.insert("ROCKET_PORT".into(), port_str.clone());
            if svc.command == "trunk" {
                replace_or_push_port_flag(&mut args, "--port", &port_str);
            }
        }
        Some(StackKind::FastApi) => {
            replace_or_push_port_flag(&mut args, "--port", &port_str);
        }
        Some(StackKind::Flask) => {
            env.insert("FLASK_RUN_PORT".into(), port_str.clone());
            replace_or_push_port_flag(&mut args, "--port", &port_str);
        }
        Some(StackKind::Django) => {
            let mut replaced = false;
            for arg in &mut args {
                if let Some((h, p)) = arg.rsplit_once(':')
                    && !p.is_empty()
                    && p.chars().all(|c| c.is_ascii_digit())
                    && !h.is_empty()
                {
                    *arg = format!("{h}:{new_port}");
                    replaced = true;
                } else if !arg.is_empty()
                    && arg.chars().all(|c| c.is_ascii_digit())
                    && arg.parse::<u16>().is_ok()
                {
                    *arg = port_str.clone();
                    replaced = true;
                }
            }
            if !replaced {
                args.push(format!("127.0.0.1:{new_port}"));
            }
        }
        Some(StackKind::MkDocs) => {
            let mut replaced = false;
            for i in 0..args.len().saturating_sub(1) {
                if args[i] == "--dev-addr" {
                    let host = args[i + 1]
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or("127.0.0.1");
                    args[i + 1] = format!("{host}:{new_port}");
                    replaced = true;
                }
            }
            if !replaced {
                args.push("--dev-addr".into());
                args.push(format!("127.0.0.1:{new_port}"));
            }
        }
        Some(StackKind::StaticSite) => {
            let mut replaced = false;
            if let Some(idx) = args.iter().position(|a| a == "http.server") {
                for slot in args.iter_mut().skip(idx + 1) {
                    if !slot.is_empty()
                        && slot.chars().all(|c| c.is_ascii_digit())
                        && slot.parse::<u16>().is_ok()
                    {
                        *slot = port_str.clone();
                        replaced = true;
                        break;
                    }
                }
            }
            if !replaced {
                args.push(port_str.clone());
            }
        }
        _ => {
            env.insert("PORT".into(), port_str.clone());
        }
    }

    DynamicPortPlan {
        original_port: svc.port,
        new_port,
        modified_args: args,
        extra_env: env,
        active_url: format!("http://127.0.0.1:{new_port}"),
    }
}

/// Rewrites the `:old_port` authority segment in an HTTP URL to `:new_port`.
pub fn rewrite_url_port(url: &str, old_port: u16, new_port: u16) -> String {
    let needle = format!(":{old_port}");
    if let Some(pos) = url.find(&needle) {
        let after = pos + needle.len();
        if url[after..].is_empty()
            || url[after..].starts_with('/')
            || url[after..].starts_with('?')
            || url[after..].starts_with('#')
        {
            let mut out = url.to_string();
            out.replace_range(pos..after, &format!(":{new_port}"));
            return out;
        }
    }
    url.to_string()
}

/// Rewrites a service's readiness probe target to match a dynamically assigned port.
pub fn rewrite_probe_port(
    probe: &crate::models::ReadinessProbe,
    old_port: u16,
    new_port: u16,
) -> crate::models::ReadinessProbe {
    let mut updated = probe.clone();
    match &mut updated {
        crate::models::ReadinessProbe::Tcp { port, .. } => {
            if *port == old_port {
                *port = new_port;
            }
        }
        crate::models::ReadinessProbe::Http { url, .. } => {
            *url = rewrite_url_port(url, old_port, new_port);
        }
    }
    updated
}

fn replace_or_push_port_flag(args: &mut Vec<String>, flag: &str, value: &str) {
    for i in 0..args.len() {
        if args[i] == flag {
            if i + 1 < args.len() {
                args[i + 1] = value.to_string();
            } else {
                args.push(value.to_string());
            }
            return;
        }
        if args[i].starts_with(&format!("{flag}=")) {
            args[i] = format!("{flag}={value}");
            return;
        }
    }
    args.push(flag.to_string());
    args.push(value.to_string());
}

fn replace_or_push_eq_flag(args: &mut Vec<String>, prefix: &str, value: &str) {
    for arg in args.iter_mut() {
        if arg.starts_with(prefix) {
            *arg = format!("{prefix}{value}");
            return;
        }
    }
    args.push(format!("{prefix}{value}"));
}

fn replace_inline_port(raw: &str, prefix: &str, new_port: u16) -> String {
    raw.split_whitespace()
        .map(|tok| {
            if tok.starts_with(prefix) {
                format!("{prefix}{new_port}")
            } else {
                tok.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Stops an explicitly confirmed, user-owned external process holding a conflicting port.
/// Refuses foreign-UID processes, PID <= 1, DevPanel itself, or any PID whose start time changed.
pub fn stop_conflicting_owned_process(identity: &ProcessIdentity) -> Result<()> {
    let live = verify_ownership(identity)?;
    if live.pid <= 1 || live.pid == std::process::id() {
        return Err(DevPanelError::Security(
            "Refusing to terminate system or DevPanel process".into(),
        ));
    }
    // Terminate the individual conflicting PID (not its unrelated process group).
    match nix::sys::signal::kill(nix::unistd::Pid::from_raw(live.pid as i32), Signal::SIGTERM) {
        Ok(()) => Ok(()),
        Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(e) => Err(DevPanelError::Process(format!(
            "Failed to send SIGTERM to pid {}: {e}",
            live.pid
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ApprovalRecord, CommandSource, ReadinessProbe, StackKind};
    use std::path::PathBuf;

    fn sample_svc(stack: StackKind, cmd: &str, args: &[&str], port: u16) -> ServiceConfig {
        ServiceConfig {
            id: "s1".into(),
            project_id: "p1".into(),
            name: "svc".into(),
            stack: Some(stack),
            command: cmd.into(),
            args: args.iter().map(|s| (*s).to_string()).collect(),
            use_shell: false,
            cwd: PathBuf::from("."),
            port: Some(port),
            url: Some(format!("http://127.0.0.1:{port}")),
            env: BTreeMap::new(),
            env_file: None,
            depends_on: Vec::new(),
            readiness_probe: None,
            restart_policy: None,
            lan_config: Default::default(),
            source: CommandSource::UserCreated,
            approval: ApprovalRecord::default(),
            auto_open_browser: false,
            color_hint: None,
        }
    }

    #[test]
    fn find_next_free_port_skips_bound_and_reserved_ports() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy_port = held.local_addr().unwrap().port();
        let mut avoid = std::collections::BTreeSet::new();
        avoid.insert(busy_port.saturating_add(1));
        let picked = find_next_free_port_avoiding(busy_port, 50, &avoid).unwrap();
        assert_ne!(picked, busy_port);
        assert_ne!(picked, busy_port.saturating_add(1));
    }

    #[test]
    fn dynamic_port_plan_uses_official_flags_across_all_stacks() {
        let next = build_dynamic_port_plan(
            &sample_svc(StackKind::NextJs, "npm", &["run", "dev"], 3000),
            3001,
        );
        assert_eq!(next.modified_args, ["run", "dev", "--", "-p", "3001"]);
        assert_eq!(next.extra_env.get("PORT").map(String::as_str), Some("3001"));

        let vite =
            build_dynamic_port_plan(&sample_svc(StackKind::Vite, "pnpm", &["dev"], 5173), 5174);
        assert_eq!(
            vite.modified_args,
            ["dev", "--port", "5174", "--strictPort"]
        );

        let expo = build_dynamic_port_plan(
            &sample_svc(StackKind::Expo, "npm", &["run", "start"], 8081),
            8082,
        );
        assert_eq!(
            expo.extra_env.get("RCT_METRO_PORT").map(String::as_str),
            Some("8082")
        );
        assert!(
            expo.modified_args
                .windows(2)
                .any(|w| w == ["--port", "8082"])
        );

        let lar = build_dynamic_port_plan(
            &sample_svc(
                StackKind::Laravel,
                "php",
                &["artisan", "serve", "--host=127.0.0.1", "--port=8000"],
                8000,
            ),
            8001,
        );
        assert!(lar.modified_args.contains(&"--port=8001".to_string()));
        assert_eq!(
            lar.extra_env.get("SERVER_PORT").map(String::as_str),
            Some("8001")
        );

        let php = build_dynamic_port_plan(
            &sample_svc(
                StackKind::PhpBuiltin,
                "php",
                &["-S", "127.0.0.1:8080", "-t", "public"],
                8080,
            ),
            8085,
        );
        assert!(php.modified_args.contains(&"127.0.0.1:8085".to_string()));

        let spring = build_dynamic_port_plan(
            &sample_svc(StackKind::SpringBoot, "./mvnw", &["spring-boot:run"], 8080),
            8090,
        );
        assert_eq!(
            spring.extra_env.get("SERVER_PORT").map(String::as_str),
            Some("8090")
        );
        assert!(
            spring
                .modified_args
                .iter()
                .any(|a| a.contains("--server.port=8090"))
        );

        let django = build_dynamic_port_plan(
            &sample_svc(
                StackKind::Django,
                "python3",
                &["manage.py", "runserver", "127.0.0.1:8000"],
                8000,
            ),
            8002,
        );
        assert!(django.modified_args.contains(&"127.0.0.1:8002".to_string()));

        let mkdocs = build_dynamic_port_plan(
            &sample_svc(
                StackKind::MkDocs,
                "mkdocs",
                &["serve", "--dev-addr", "127.0.0.1:8000"],
                8000,
            ),
            8003,
        );
        assert!(mkdocs.modified_args.contains(&"127.0.0.1:8003".to_string()));

        let static_site = build_dynamic_port_plan(
            &sample_svc(
                StackKind::StaticSite,
                "python3",
                &["-m", "http.server", "8080", "--bind", "127.0.0.1"],
                8080,
            ),
            8089,
        );
        assert_eq!(static_site.modified_args[2], "8089");

        let compose = sample_svc(StackKind::DockerCompose, "docker", &["compose", "up"], 5432);
        assert!(!supports_dynamic_port(&compose));

        let probe = ReadinessProbe::Http {
            url: "http://127.0.0.1:3000/health".into(),
            expected_status_min: 200,
            expected_status_max: 299,
            timeout_ms: 1000,
            interval_ms: 200,
            max_wait_ms: 5000,
        };
        let rewritten = rewrite_probe_port(&probe, 3000, 3001);
        assert!(matches!(
            rewritten,
            ReadinessProbe::Http { ref url, .. } if url == "http://127.0.0.1:3001/health"
        ));
        let tcp_probe = ReadinessProbe::Tcp {
            host: "127.0.0.1".into(),
            port: 3000,
            timeout_ms: 1000,
            interval_ms: 200,
            max_wait_ms: 5000,
        };
        assert!(matches!(
            rewrite_probe_port(&tcp_probe, 3000, 3005),
            ReadinessProbe::Tcp { port: 3005, .. }
        ));

        assert_eq!(
            rewrite_url_port("http://127.0.0.1:8080?x=1", 8080, 8085),
            "http://127.0.0.1:8085?x=1"
        );
        assert_eq!(
            rewrite_url_port("http://127.0.0.1:8080#top", 8080, 8085),
            "http://127.0.0.1:8085#top"
        );
        assert_eq!(
            rewrite_url_port("http://127.0.0.1:80801/api", 8080, 8085),
            "http://127.0.0.1:80801/api"
        );
    }
}
