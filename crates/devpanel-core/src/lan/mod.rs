use crate::error::{DevPanelError, Result};
use crate::models::{ServiceConfig, StackKind};
use qrcode::{EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;

/// Result of transforming a service configuration to bind on LAN (`0.0.0.0`) after
/// explicit user confirmation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanActivationPlan {
    pub service_id: String,
    pub lan_ip: String,
    pub lan_url: String,
    pub modified_command: String,
    pub modified_args: Vec<String>,
    pub extra_env: BTreeMap<String, String>,
    pub original_bind_host: Option<String>,
}

/// Pure boolean QR matrix for native egui/canvas rendering without external image files.
#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
    pub payload: String,
}

impl QrMatrix {
    pub fn generate(url: &str) -> Result<Self> {
        let code = QrCode::with_error_correction_level(url.as_bytes(), EcLevel::M)
            .map_err(|e| DevPanelError::Validation(format!("QR generation failed: {e}")))?;
        let width = code.width();
        let modules: Vec<bool> = code
            .to_colors()
            .into_iter()
            .map(|c| matches!(c, qrcode::Color::Dark))
            .collect();
        Ok(Self {
            size: width,
            modules,
            payload: url.to_string(),
        })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.modules
            .get(y * self.size + x)
            .copied()
            .unwrap_or(false)
    }

    /// Renders a compact Unicode half-block preview suitable for CLI/diagnostics.
    pub fn to_ascii(&self) -> String {
        let mut out = String::new();
        for y in (0..self.size).step_by(2) {
            for x in 0..self.size {
                let top = self.is_dark(x, y);
                let bot = self.is_dark(x, y + 1);
                let ch = match (top, bot) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                };
                out.push(ch);
            }
            out.push('\n');
        }
        out
    }
}

/// Detects the preferred non-loopback local LAN IPv4 address.
pub fn detect_lan_ipv4() -> Option<String> {
    if let Ok(IpAddr::V4(v4)) = local_ip_address::local_ip()
        && !v4.is_loopback()
        && !v4.is_link_local()
        && !v4.is_unspecified()
    {
        return Some(v4.to_string());
    }
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (name, ip) in ifaces {
            if let IpAddr::V4(v4) = ip
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_unspecified()
                && (name.starts_with("en") || name.starts_with("bridge"))
            {
                return Some(v4.to_string());
            }
        }
    }
    None
}

/// Builds a stack-specific LAN bind transformation.
///
/// Requires `confirmed == true` and global `lan_enabled == true`; refuses silently exposing
/// any service to the local network without explicit user confirmation.
pub fn build_lan_activation_plan(
    svc: &ServiceConfig,
    lan_enabled_globally: bool,
    confirmed: bool,
    lan_ip_override: Option<&str>,
) -> Result<LanActivationPlan> {
    if !lan_enabled_globally {
        return Err(DevPanelError::ConsentRequired(
            "LAN exposure is disabled by default. Enable it in Settings or confirm LAN access first."
                .into(),
        ));
    }
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(format!(
            "Explicit confirmation is required before exposing '{}' to the local network.",
            svc.name
        )));
    }
    let port = svc.port.ok_or_else(|| {
        DevPanelError::Validation(format!(
            "Service '{}' has no configured port for LAN QR exposure.",
            svc.name
        ))
    })?;
    let lan_ip = lan_ip_override
        .map(str::to_string)
        .or_else(detect_lan_ipv4)
        .ok_or_else(|| {
            DevPanelError::NotFound("Could not detect an active local LAN IPv4 address.".into())
        })?;

    let mut args = svc.args.clone();
    let mut env = BTreeMap::new();
    let original_bind_host = detect_existing_bind_host(&args);

    if !svc.lan_config.custom_lan_args.is_empty() {
        args.extend(svc.lan_config.custom_lan_args.clone());
    } else {
        match svc.stack.as_ref() {
            Some(StackKind::Vite) => {
                // npm/pnpm require `--` before passing flags to underlying Vite binary.
                ensure_passthrough_separator(&svc.command, &mut args);
                replace_or_push_flag(&mut args, "--host", "0.0.0.0");
            }
            Some(StackKind::NextJs) => {
                ensure_passthrough_separator(&svc.command, &mut args);
                replace_or_push_flag(&mut args, "-H", "0.0.0.0");
            }
            Some(StackKind::Expo) => {
                // Force Metro to advertise the Mac's exact LAN IP even with VPN/Docker bridges.
                env.insert("REACT_NATIVE_PACKAGER_HOSTNAME".to_string(), lan_ip.clone());
                ensure_passthrough_separator(&svc.command, &mut args);
                replace_or_push_flag(&mut args, "--host", "lan");
            }
            Some(StackKind::ReactNative) => {
                env.insert("REACT_NATIVE_PACKAGER_HOSTNAME".to_string(), lan_ip.clone());
                ensure_passthrough_separator(&svc.command, &mut args);
                replace_or_push_flag(&mut args, "--host", "0.0.0.0");
            }
            Some(StackKind::Laravel) => {
                let mut replaced = false;
                for arg in &mut args {
                    if arg.starts_with("--host=") {
                        *arg = "--host=0.0.0.0".to_string();
                        replaced = true;
                    }
                }
                if !replaced {
                    args.push("--host=0.0.0.0".to_string());
                }
            }
            Some(StackKind::PhpBuiltin) => {
                for i in 0..args.len() {
                    if args[i] == "-S" && i + 1 < args.len() {
                        args[i + 1] = format!("0.0.0.0:{port}");
                    } else if args[i].starts_with("-S") && args[i].len() > 2 {
                        args[i] = format!("-S0.0.0.0:{port}");
                    }
                }
            }
            Some(StackKind::SpringBoot) => {
                // Spring Boot relaxed binding honors SERVER_ADDRESS alongside CLI args.
                env.insert("SERVER_ADDRESS".to_string(), "0.0.0.0".to_string());
                let mut replaced = false;
                for arg in &mut args {
                    if arg.starts_with("--server.address=") {
                        *arg = "--server.address=0.0.0.0".to_string();
                        replaced = true;
                    } else if let Some(rest) = arg.strip_prefix("-Dspring-boot.run.arguments=") {
                        if rest.contains("--server.address=") {
                            let merged = rest
                                .split_whitespace()
                                .map(|tok| {
                                    if tok.starts_with("--server.address=") {
                                        "--server.address=0.0.0.0"
                                    } else {
                                        tok
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join(" ");
                            *arg = format!("-Dspring-boot.run.arguments={merged}");
                        } else {
                            *arg = format!(
                                "-Dspring-boot.run.arguments={rest} --server.address=0.0.0.0"
                            );
                        }
                        replaced = true;
                    } else if let Some(rest) = arg.strip_prefix("--args=") {
                        if rest.contains("--server.address=") {
                            let merged = rest
                                .split_whitespace()
                                .map(|tok| {
                                    if tok.starts_with("--server.address=") {
                                        "--server.address=0.0.0.0"
                                    } else {
                                        tok
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join(" ");
                            *arg = format!("--args={merged}");
                        } else {
                            *arg = format!("--args={rest} --server.address=0.0.0.0");
                        }
                        replaced = true;
                    }
                }
                if !replaced {
                    if svc.command.contains("mvn") {
                        args.push("-Dspring-boot.run.arguments=--server.address=0.0.0.0".into());
                    } else if svc.command.contains("gradle") {
                        args.push("--args=--server.address=0.0.0.0".into());
                    }
                }
            }
            Some(StackKind::RustCargo | StackKind::RustCargoWatch) => {
                env.insert("HOST".to_string(), "0.0.0.0".to_string());
                env.insert("BIND_ADDRESS".to_string(), "0.0.0.0".to_string());
                env.insert("ROCKET_ADDRESS".to_string(), "0.0.0.0".to_string());
            }
            Some(StackKind::FastApi | StackKind::Flask) => {
                replace_or_push_flag(&mut args, "--host", "0.0.0.0");
            }
            Some(StackKind::Django) => {
                let target = format!("0.0.0.0:{port}");
                let mut replaced = false;
                for arg in &mut args {
                    if arg.starts_with("127.0.0.1:")
                        || arg.starts_with("localhost:")
                        || (!arg.is_empty()
                            && arg.chars().all(|c| c.is_ascii_digit())
                            && arg.parse::<u16>().is_ok())
                    {
                        *arg = target.clone();
                        replaced = true;
                    }
                }
                if !replaced {
                    args.push(target);
                }
            }
            Some(StackKind::MkDocs) => {
                replace_or_push_flag(&mut args, "--dev-addr", &format!("0.0.0.0:{port}"));
            }
            Some(StackKind::StaticSite) => {
                replace_or_push_flag(&mut args, "--bind", "0.0.0.0");
            }
            Some(StackKind::CreateReactApp | StackKind::Fastify) => {
                env.insert("HOST".to_string(), "0.0.0.0".to_string());
                env.insert("BIND_ADDRESS".to_string(), "0.0.0.0".to_string());
            }
            _ => {
                env.insert("HOST".to_string(), "0.0.0.0".to_string());
                env.insert("BIND_ADDRESS".to_string(), "0.0.0.0".to_string());
            }
        }
    }

    let lan_url = if matches!(svc.stack, Some(StackKind::Expo)) {
        format!("exp://{lan_ip}:{port}")
    } else {
        format!("http://{lan_ip}:{port}")
    };

    Ok(LanActivationPlan {
        service_id: svc.id.clone(),
        lan_ip: lan_ip.clone(),
        lan_url,
        modified_command: svc.command.clone(),
        modified_args: args,
        extra_env: env,
        original_bind_host,
    })
}

fn ensure_passthrough_separator(command: &str, args: &mut Vec<String>) {
    let base = std::path::Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command);
    // Per official CLI docs: npm requires `--` to forward flags; pnpm v7+, yarn v1+, and bun forward directly.
    if base == "npm" && !args.iter().any(|a| a == "--") {
        args.push("--".to_string());
    }
}

fn replace_or_push_flag(args: &mut Vec<String>, flag: &str, value: &str) {
    for i in 0..args.len() {
        if args[i] == flag {
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                args[i + 1] = value.to_string();
            } else {
                args.insert(i + 1, value.to_string());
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

fn detect_existing_bind_host(args: &[String]) -> Option<String> {
    for (i, arg) in args.iter().enumerate() {
        if let Some(rest) = arg.strip_prefix("--host=") {
            return Some(rest.to_string());
        }
        if let Some(rest) = arg.strip_prefix("--server.address=") {
            return Some(rest.to_string());
        }
        if arg == "-S"
            && let Some(next) = args.get(i + 1)
            && let Some((h, _)) = next.rsplit_once(':')
        {
            return Some(h.to_string());
        }
        if (arg == "--host" || arg == "-H") && i + 1 < args.len() {
            return Some(args[i + 1].clone());
        }
    }
    Some("127.0.0.1".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CommandSource, ServiceLanConfig};
    use std::path::PathBuf;

    fn make_svc(stack: StackKind, command: &str, args: Vec<&str>, port: u16) -> ServiceConfig {
        ServiceConfig {
            id: "s1".into(),
            project_id: "p1".into(),
            name: "svc".into(),
            cwd: PathBuf::from("/tmp"),
            command: command.into(),
            args: args.into_iter().map(str::to_string).collect(),
            use_shell: false,
            env: BTreeMap::new(),
            env_file: None,
            port: Some(port),
            url: None,
            stack: Some(stack),
            depends_on: vec![],
            readiness_probe: None,
            restart_policy: Default::default(),
            auto_open_browser: false,
            color_hint: None,
            lan_config: ServiceLanConfig {
                supported: true,
                ..Default::default()
            },
            source: CommandSource::default(),
            approval: Default::default(),
        }
    }

    #[test]
    fn lan_plan_merges_spring_args_handles_php_compact_and_django_bare_port() {
        let spring = make_svc(
            StackKind::SpringBoot,
            "./mvnw",
            vec![
                "spring-boot:run",
                "-Dspring-boot.run.arguments=--server.port=9090",
            ],
            9090,
        );
        let plan = build_lan_activation_plan(&spring, true, true, Some("192.168.1.10")).unwrap();
        assert_eq!(
            plan.modified_args
                .iter()
                .filter(|a| a.starts_with("-Dspring-boot.run.arguments="))
                .count(),
            1
        );
        assert!(
            plan.modified_args
                .iter()
                .any(|a| a.contains("--server.port=9090") && a.contains("--server.address=0.0.0.0"))
        );

        let php = make_svc(StackKind::PhpBuiltin, "php", vec!["-S127.0.0.1:8080"], 8080);
        let php_plan = build_lan_activation_plan(&php, true, true, Some("192.168.1.10")).unwrap();
        assert!(php_plan.modified_args.contains(&"-S0.0.0.0:8080".into()));

        let django = make_svc(
            StackKind::Django,
            "python3",
            vec!["manage.py", "runserver", "8000"],
            8000,
        );
        let dj_plan = build_lan_activation_plan(&django, true, true, Some("192.168.1.10")).unwrap();
        assert!(dj_plan.modified_args.contains(&"0.0.0.0:8000".into()));

        let mut args = vec!["--host".into(), "--debug".into()];
        replace_or_push_flag(&mut args, "--host", "0.0.0.0");
        assert_eq!(args, vec!["--host", "0.0.0.0", "--debug"]);
    }
}
