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
    let pid_to_svc: BTreeMap<u32, (&str, &str)> = managed_services
        .iter()
        .filter_map(|svc| {
            let ident = managed_pids.get(&svc.id)?;
            Some((ident.pid, (svc.id.as_str(), svc.name.as_str())))
        })
        .collect();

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
        let Some(tag) = line.chars().next() else {
            continue;
        };
        let val = &line[1..];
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
    let start = start_port.max(1024);
    for offset in 0..max_scan {
        let candidate = start.checked_add(offset)?;
        let v4 =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), candidate)).is_ok();
        let v6 =
            TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), candidate)).is_ok();
        if v4 && v6 {
            return Some(candidate);
        }
    }
    None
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
