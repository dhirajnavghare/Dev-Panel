use crate::error::{DevPanelError, Result};
use crate::models::{CustomAction, CustomDetectorDef, SystemServiceDef};
use std::collections::HashSet;
use std::sync::Arc;

/// Operational health reported by a `FeatureModule`.
#[derive(Debug, Clone)]
pub struct ModuleHealth {
    pub healthy: bool,
    pub summary: String,
}

impl ModuleHealth {
    pub fn ok(summary: impl Into<String>) -> Self {
        Self {
            healthy: true,
            summary: summary.into(),
        }
    }

    pub fn degraded(summary: impl Into<String>) -> Self {
        Self {
            healthy: false,
            summary: summary.into(),
        }
    }
}

/// Static Rust feature module extension contract.
pub trait FeatureModule: Send + Sync {
    /// Stable unique identifier (e.g. `"devpanel.process_supervisor"`).
    fn id(&self) -> &'static str;
    /// Human-readable display name.
    fn name(&self) -> &'static str;
    /// Concise summary of responsibilities.
    fn description(&self) -> &'static str;
    /// Delivery phase (`1`..=`4`).
    fn phase(&self) -> u8;

    /// Called once when registered in the central `ModuleRegistry`.
    fn on_register(&self) -> Result<()> {
        Ok(())
    }

    /// Reports current operational health for diagnostics UI.
    fn health_check(&self) -> ModuleHealth {
        ModuleHealth::ok("Active")
    }

    /// Optional built-in detectors contributed by this module.
    fn provides_detectors(&self) -> Vec<CustomDetectorDef> {
        Vec::new()
    }

    /// Optional built-in custom actions contributed by this module.
    fn provides_actions(&self) -> Vec<CustomAction> {
        Vec::new()
    }

    /// Optional built-in system services contributed by this module.
    fn provides_services(&self) -> Vec<SystemServiceDef> {
        Vec::new()
    }

    /// Called during orderly engine shutdown.
    fn shutdown(&self) {}
}

/// Metadata summary returned to UI diagnostics.
#[derive(Debug, Clone)]
pub struct ModuleSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub phase: u8,
    pub health: ModuleHealth,
}

/// Central registry for static Rust `FeatureModule` implementations.
#[derive(Default)]
pub struct ModuleRegistry {
    modules: Vec<Arc<dyn FeatureModule>>,
    ids: HashSet<String>,
}

impl ModuleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, module: Arc<dyn FeatureModule>) -> Result<()> {
        let id = module.id();
        if id.trim().is_empty() {
            return Err(DevPanelError::Validation(
                "FeatureModule id cannot be empty".into(),
            ));
        }
        if !self.ids.insert(id.to_string()) {
            return Err(DevPanelError::AlreadyExists(format!(
                "FeatureModule '{id}' is already registered"
            )));
        }
        module.on_register()?;
        self.modules.push(module);
        Ok(())
    }

    pub fn summaries(&self) -> Vec<ModuleSummary> {
        self.modules
            .iter()
            .map(|m| ModuleSummary {
                id: m.id().to_string(),
                name: m.name().to_string(),
                description: m.description().to_string(),
                phase: m.phase(),
                health: m.health_check(),
            })
            .collect()
    }

    pub fn contributed_detectors(&self) -> Vec<CustomDetectorDef> {
        self.modules
            .iter()
            .flat_map(|m| m.provides_detectors())
            .collect()
    }

    pub fn contributed_actions(&self) -> Vec<CustomAction> {
        self.modules
            .iter()
            .flat_map(|m| m.provides_actions())
            .collect()
    }

    pub fn contributed_services(&self) -> Vec<SystemServiceDef> {
        self.modules
            .iter()
            .flat_map(|m| m.provides_services())
            .collect()
    }

    pub fn shutdown_all(&self) {
        for module in self.modules.iter().rev() {
            module.shutdown();
        }
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }
}

macro_rules! builtin_module {
    ($struct_name:ident, $id:expr, $name:expr, $desc:expr, $phase:expr) => {
        pub struct $struct_name;

        impl FeatureModule for $struct_name {
            fn id(&self) -> &'static str {
                $id
            }
            fn name(&self) -> &'static str {
                $name
            }
            fn description(&self) -> &'static str {
                $desc
            }
            fn phase(&self) -> u8 {
                $phase
            }
        }
    };
}

builtin_module!(
    CoreProcessModule,
    "devpanel.core_process",
    "Core Process Manager",
    "Project onboarding, stack detection, process-group supervision, PID-reuse protection, ANSI logs, and custom actions.",
    1
);
builtin_module!(
    SystemServicesModule,
    "devpanel.system_services",
    "System Services, DAG & Ports",
    "Homebrew & LaunchAgent integration, readiness probes, dependency DAG ordering, native port discovery, and Docker detection.",
    2
);
builtin_module!(
    HistoryDiscoveryModule,
    "devpanel.history_discovery",
    "History & Workspace Discovery",
    "Opt-in in-memory Zsh/Bash/session parser with metafication decoding, secret redaction, command blocking, and folder scanning.",
    3
);
builtin_module!(
    ObservabilityModule,
    "devpanel.observability",
    "Observability & Crash Recovery",
    "Merged chronological log streaming, tree-wide CPU/RSS monitoring, and exponential-backoff crash recovery.",
    4
);
builtin_module!(
    RuntimeManagerModule,
    "devpanel.runtime_manager",
    "Runtime Version Control",
    "Per-project Node.js and Java version discovery across nvm, fnm, Volta, mise, asdf, Homebrew, and SDKMAN.",
    4
);
builtin_module!(
    LanExposureModule,
    "devpanel.lan_qr",
    "LAN Exposure & QR",
    "Opt-in LAN binding with explicit confirmation, stack-specific host overrides, QR generation, and automatic localhost restoration.",
    4
);
builtin_module!(
    McpBridgeModule,
    "devpanel.mcp_bridge",
    "Scoped MCP Bridge",
    "Local 0600 UDS IPC server with peer UID verification for devpanel-mcp.",
    4
);

/// Creates a registry populated with all built-in DevPanel feature modules.
pub fn default_registry() -> Result<ModuleRegistry> {
    let mut reg = ModuleRegistry::new();
    reg.register(Arc::new(CoreProcessModule))?;
    reg.register(Arc::new(SystemServicesModule))?;
    reg.register(Arc::new(HistoryDiscoveryModule))?;
    reg.register(Arc::new(ObservabilityModule))?;
    reg.register(Arc::new(RuntimeManagerModule))?;
    reg.register(Arc::new(LanExposureModule))?;
    reg.register(Arc::new(McpBridgeModule))?;
    Ok(reg)
}
