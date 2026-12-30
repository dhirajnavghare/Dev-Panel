use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Current configuration and state schema version.
pub const SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_log_buffer_lines() -> usize {
    5_000
}

fn default_grace_period_ms() -> u64 {
    5_000
}

fn default_mcp_http_port() -> u16 {
    39_742
}

fn default_max_retries() -> u32 {
    3
}

fn default_backoff_initial_ms() -> u64 {
    1_000
}

fn default_backoff_multiplier() -> f64 {
    2.0
}

fn default_backoff_max_ms() -> u64 {
    30_000
}

fn default_healthy_reset_secs() -> u64 {
    60
}

/// Top-level application settings stored in `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub general: GeneralSettings,
    #[serde(default)]
    pub history: HistorySettings,
    #[serde(default)]
    pub lan: LanSettings,
    #[serde(default)]
    pub mcp: McpSettings,
    #[serde(default)]
    pub crash_recovery: CrashRecoveryDefaults,
    #[serde(default)]
    pub shortcuts: crate::shortcuts::ShortcutsConfig,
    #[serde(default)]
    pub clipboard: crate::clipboard::ClipboardSettings,
    #[serde(default)]
    pub favorite_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub recent_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub favorite_project_ids: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            general: GeneralSettings::default(),
            history: HistorySettings::default(),
            lan: LanSettings::default(),
            mcp: McpSettings::default(),
            crash_recovery: CrashRecoveryDefaults::default(),
            shortcuts: crate::shortcuts::ShortcutsConfig::default(),
            clipboard: crate::clipboard::ClipboardSettings::default(),
            favorite_dirs: Vec::new(),
            recent_dirs: Vec::new(),
            favorite_project_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralSettings {
    #[serde(default = "default_theme")]
    pub theme: ThemeMode,
    #[serde(default = "default_log_buffer_lines")]
    pub log_buffer_lines: usize,
    #[serde(default = "default_grace_period_ms")]
    pub stop_grace_period_ms: u64,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub default_quit_action: QuitAction,
    #[serde(default = "default_true")]
    pub capture_login_shell_env: bool,
    #[serde(default = "default_true")]
    pub auto_reassign_port: bool,
    #[serde(default)]
    pub preferred_shell: Option<String>,
    #[serde(default)]
    pub preferred_editor: Option<String>,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
}

fn default_update_channel() -> String {
    "stable".to_string()
}

fn default_theme() -> ThemeMode {
    ThemeMode::Dark
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            log_buffer_lines: default_log_buffer_lines(),
            stop_grace_period_ms: default_grace_period_ms(),
            close_to_tray: true,
            default_quit_action: QuitAction::Ask,
            capture_login_shell_env: true,
            auto_reassign_port: true,
            preferred_shell: None,
            preferred_editor: None,
            onboarding_completed: false,
            auto_check_updates: true,
            update_channel: default_update_channel(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuitAction {
    #[default]
    Ask,
    StopAll,
    Detach,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HistorySettings {
    /// Explicitly opt-in: defaults to false. Never scans without consent.
    #[serde(default)]
    pub opted_in: bool,
    #[serde(default)]
    pub include_zsh: bool,
    #[serde(default)]
    pub include_bash: bool,
    #[serde(default)]
    pub include_terminal_sessions: bool,
    #[serde(default)]
    pub scan_roots: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LanSettings {
    /// Disabled by default for safety. Requires explicit user confirmation per service.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub preferred_interface: Option<String>,
    #[serde(default = "default_true")]
    pub auto_restore_on_stop: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpSettings {
    #[serde(default = "default_true")]
    pub uds_enabled: bool,
    /// Optional localhost-only Streamable HTTP server (disabled by default).
    #[serde(default)]
    pub http_enabled: bool,
    #[serde(default = "default_mcp_http_port")]
    pub http_port: u16,
    #[serde(default = "default_max_mcp_logs")]
    pub max_log_lines: usize,
}

fn default_max_mcp_logs() -> usize {
    500
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            uds_enabled: true,
            http_enabled: false,
            http_port: default_mcp_http_port(),
            max_log_lines: default_max_mcp_logs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrashRecoveryDefaults {
    #[serde(default)]
    pub policy: RestartPolicy,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_backoff_initial_ms")]
    pub initial_delay_ms: u64,
    #[serde(default = "default_backoff_multiplier")]
    pub multiplier: f64,
    #[serde(default = "default_backoff_max_ms")]
    pub max_delay_ms: u64,
    #[serde(default = "default_healthy_reset_secs")]
    pub healthy_reset_secs: u64,
}

impl Default for CrashRecoveryDefaults {
    fn default() -> Self {
        Self {
            policy: RestartPolicy::Disabled,
            max_retries: default_max_retries(),
            initial_delay_ms: default_backoff_initial_ms(),
            multiplier: default_backoff_multiplier(),
            max_delay_ms: default_backoff_max_ms(),
            healthy_reset_secs: default_healthy_reset_secs(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RestartPolicy {
    #[default]
    Disabled,
    OnFailure,
    Always,
}

/// Persisted projects catalog stored in `projects.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub projects: Vec<Project>,
}

impl Default for ProjectsConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            projects: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: PathBuf,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub detected_stacks: Vec<StackKind>,
    #[serde(default)]
    pub services: Vec<ServiceConfig>,
    #[serde(default)]
    pub custom_actions: Vec<CustomAction>,
    #[serde(default)]
    pub env_files: Vec<PathBuf>,
    #[serde(default)]
    pub runtime: ProjectRuntimeConfig,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    #[serde(default = "Utc::now")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackKind {
    JavaMaven,
    JavaGradle,
    SpringBoot,
    NodeNpm,
    NodePnpm,
    NodeYarn,
    NodeBun,
    NextJs,
    Vite,
    CreateReactApp,
    Fastify,
    Expo,
    ReactNative,
    PhpBuiltin,
    Laravel,
    LaravelQueue,
    LaravelHorizon,
    RustCargo,
    RustCargoWatch,
    Python,
    FastApi,
    Flask,
    Django,
    MkDocs,
    StaticSite,
    Makefile,
    DockerCompose,
    Custom(String),
}

impl StackKind {
    pub fn display_name(&self) -> &str {
        match self {
            StackKind::JavaMaven => "Java (Maven)",
            StackKind::JavaGradle => "Java (Gradle)",
            StackKind::SpringBoot => "Spring Boot",
            StackKind::NodeNpm => "Node.js (npm)",
            StackKind::NodePnpm => "Node.js (pnpm)",
            StackKind::NodeYarn => "Node.js (yarn)",
            StackKind::NodeBun => "Node.js (bun)",
            StackKind::NextJs => "Next.js",
            StackKind::Vite => "Vite",
            StackKind::CreateReactApp => "Create React App",
            StackKind::Fastify => "Fastify",
            StackKind::Expo => "Expo (React Native)",
            StackKind::ReactNative => "React Native",
            StackKind::PhpBuiltin => "PHP",
            StackKind::Laravel => "Laravel",
            StackKind::LaravelQueue => "Laravel Queue",
            StackKind::LaravelHorizon => "Laravel Horizon",
            StackKind::RustCargo => "Rust (cargo)",
            StackKind::RustCargoWatch => "Rust (cargo-watch)",
            StackKind::Python => "Python",
            StackKind::FastApi => "FastAPI",
            StackKind::Flask => "Flask",
            StackKind::Django => "Django",
            StackKind::MkDocs => "MkDocs",
            StackKind::StaticSite => "Static Site",
            StackKind::Makefile => "Make",
            StackKind::DockerCompose => "Docker Compose",
            StackKind::Custom(name) => name.as_str(),
        }
    }

    pub fn is_mobile_metro(&self) -> bool {
        matches!(self, StackKind::Expo | StackKind::ReactNative)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectRuntimeConfig {
    #[serde(default)]
    pub node_version: Option<String>,
    #[serde(default)]
    pub java_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CommandSource {
    #[default]
    UserCreated,
    RepoDetected,
    HistoryImported,
    CustomDetector,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ApprovalRecord {
    pub approved: bool,
    pub approved_fingerprint: Option<String>,
    pub approved_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub source_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceConfig {
    pub id: String,
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub stack: Option<StackKind>,
    /// Executable program name or path (when `use_shell` is false).
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Whether the command is run via `/bin/sh -c` (requires explicit approval).
    #[serde(default)]
    pub use_shell: bool,
    pub cwd: PathBuf,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Env file path relative to project root or absolute within project.
    #[serde(default)]
    pub env_file: Option<PathBuf>,
    /// IDs of other services (project or system) that must be ready first.
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub readiness_probe: Option<ReadinessProbe>,
    #[serde(default)]
    pub restart_policy: Option<RestartPolicy>,
    #[serde(default)]
    pub lan_config: ServiceLanConfig,
    #[serde(default)]
    pub source: CommandSource,
    #[serde(default)]
    pub approval: ApprovalRecord,
    #[serde(default)]
    pub auto_open_browser: bool,
    #[serde(default)]
    pub color_hint: Option<String>,
}

impl ServiceConfig {
    /// Displayable single-line command representation.
    pub fn display_command(&self) -> String {
        if self.args.is_empty() {
            self.command.clone()
        } else {
            format!("{} {}", self.command, self.args.join(" "))
        }
    }

    pub fn browser_url(&self) -> Option<String> {
        if let Some(ref url) = self.url
            && !url.trim().is_empty()
        {
            return Some(url.clone());
        }
        self.port.map(|p| format!("http://127.0.0.1:{p}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceLanConfig {
    #[serde(default)]
    pub supported: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub bind_host_override: Option<String>,
    #[serde(default)]
    pub custom_lan_args: Vec<String>,
}

impl Default for ServiceLanConfig {
    fn default() -> Self {
        Self {
            supported: true,
            active: false,
            bind_host_override: None,
            custom_lan_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReadinessProbe {
    Tcp {
        #[serde(default = "default_localhost")]
        host: String,
        port: u16,
        #[serde(default = "default_probe_timeout_ms")]
        timeout_ms: u64,
        #[serde(default = "default_probe_interval_ms")]
        interval_ms: u64,
        #[serde(default = "default_probe_max_wait_ms")]
        max_wait_ms: u64,
    },
    Http {
        url: String,
        #[serde(default = "default_http_ok_min")]
        expected_status_min: u16,
        #[serde(default = "default_http_ok_max")]
        expected_status_max: u16,
        #[serde(default = "default_probe_timeout_ms")]
        timeout_ms: u64,
        #[serde(default = "default_probe_interval_ms")]
        interval_ms: u64,
        #[serde(default = "default_probe_max_wait_ms")]
        max_wait_ms: u64,
    },
}

fn default_localhost() -> String {
    "127.0.0.1".to_string()
}

fn default_probe_timeout_ms() -> u64 {
    2_000
}

fn default_probe_interval_ms() -> u64 {
    500
}

fn default_probe_max_wait_ms() -> u64 {
    30_000
}

fn default_http_ok_min() -> u16 {
    200
}

fn default_http_ok_max() -> u16 {
    399
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomAction {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub use_shell: bool,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    #[serde(default)]
    pub stack_filter: Vec<StackKind>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub dangerous: bool,
    #[serde(default)]
    pub source: CommandSource,
    #[serde(default)]
    pub approval: ApprovalRecord,
}

/// Groups and named start profiles stored in `profiles.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub groups: Vec<ProjectGroup>,
    #[serde(default)]
    pub profiles: Vec<StartProfile>,
}

impl Default for ProfilesConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            groups: Vec::new(),
            profiles: vec![
                StartProfile {
                    id: "profile-fullstack".to_string(),
                    name: "Fullstack".to_string(),
                    description: Some("Start all backend, database, and frontend services.".into()),
                    service_ids: Vec::new(),
                    system_service_ids: Vec::new(),
                    is_template: true,
                },
                StartProfile {
                    id: "profile-backend".to_string(),
                    name: "Backend Only".to_string(),
                    description: Some("Start backend API and infrastructure services only.".into()),
                    service_ids: Vec::new(),
                    system_service_ids: Vec::new(),
                    is_template: true,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub service_ids: Vec<String>,
    #[serde(default)]
    pub system_service_ids: Vec<String>,
    #[serde(default)]
    pub is_template: bool,
}

/// User-defined TOML stack detectors stored in `detectors.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomDetectorsConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub detectors: Vec<CustomDetectorDef>,
}

impl Default for CustomDetectorsConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            detectors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomDetectorDef {
    pub id: String,
    pub name: String,
    /// Required files relative to the project directory.
    #[serde(default)]
    pub marker_files: Vec<String>,
    /// Optional substring check inside a specific marker file.
    #[serde(default)]
    pub content_match: Option<ContentMatch>,
    pub service_name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub use_shell: bool,
    #[serde(default)]
    pub default_port: Option<u16>,
    #[serde(default)]
    pub stack_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentMatch {
    pub file: String,
    pub contains: String,
}

/// User-defined system services stored in `services.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemServicesConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub services: Vec<SystemServiceDef>,
}

impl Default for SystemServicesConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            services: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemServiceDef {
    pub id: String,
    pub name: String,
    pub kind: SystemServiceKind,
    #[serde(default)]
    pub launchd_label: Option<String>,
    #[serde(default)]
    pub brew_formula: Option<String>,
    #[serde(default)]
    pub plist_path: Option<PathBuf>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub readiness_probe: Option<ReadinessProbe>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemServiceKind {
    Homebrew,
    LaunchAgent,
    ExternalProbe,
}

/// User-defined global custom actions stored in `actions.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomActionsConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub actions: Vec<CustomAction>,
}

impl Default for CustomActionsConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            actions: Vec::new(),
        }
    }
}

/// Runtime lifecycle status for a managed service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceLifecycle {
    Stopped,
    Starting,
    WaitingForDependency,
    Running,
    Stopping,
    Crashed,
    Failed,
    BlockedByDependency,
    NeedsApproval,
    PortConflict,
    ExternalRunning,
}

impl ServiceLifecycle {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            ServiceLifecycle::Starting
                | ServiceLifecycle::WaitingForDependency
                | ServiceLifecycle::Running
                | ServiceLifecycle::Stopping
        )
    }

    pub fn display_label(&self) -> &str {
        match self {
            ServiceLifecycle::Stopped => "Stopped",
            ServiceLifecycle::Starting => "Starting",
            ServiceLifecycle::WaitingForDependency => "Waiting",
            ServiceLifecycle::Running => "Running",
            ServiceLifecycle::Stopping => "Stopping",
            ServiceLifecycle::Crashed => "Crashed",
            ServiceLifecycle::Failed => "Failed",
            ServiceLifecycle::BlockedByDependency => "Blocked",
            ServiceLifecycle::NeedsApproval => "Needs Approval",
            ServiceLifecycle::PortConflict => "Port Conflict",
            ServiceLifecycle::ExternalRunning => "External",
        }
    }
}

/// Unique macOS process identity protecting against PID reuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub pgid: u32,
    pub uid: u32,
    pub start_time_sec: u64,
    pub start_time_usec: u64,
}

/// Persisted active lease written to `state.json` for relaunch re-attach and safe cleanup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeState {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub leases: BTreeMap<String, ProcessLease>,
    #[serde(default)]
    pub last_updated: DateTime<Utc>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            leases: BTreeMap::new(),
            last_updated: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessLease {
    pub service_id: String,
    pub project_id: String,
    pub identity: ProcessIdentity,
    pub command_fingerprint: String,
    pub port: Option<u16>,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub lan_was_active: bool,
    #[serde(default)]
    pub original_bind_host: Option<String>,
}

/// Live telemetry snapshot for a managed service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceRuntimeStatus {
    pub service_id: String,
    pub lifecycle: ServiceLifecycle,
    pub identity: Option<ProcessIdentity>,
    pub started_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    pub last_error: Option<String>,
    pub cpu_percent: f32,
    pub rss_bytes: u64,
    pub child_count: usize,
    pub restart_count: u32,
    pub probe_healthy: Option<bool>,
    pub probe_detail: Option<String>,
    pub lan_active: bool,
    pub lan_url: Option<String>,
    pub active_url: Option<String>,
    #[serde(default)]
    pub active_port: Option<u16>,
}

impl ServiceRuntimeStatus {
    pub fn stopped(service_id: impl Into<String>) -> Self {
        Self {
            service_id: service_id.into(),
            lifecycle: ServiceLifecycle::Stopped,
            identity: None,
            started_at: None,
            exit_code: None,
            last_error: None,
            cpu_percent: 0.0,
            rss_bytes: 0,
            child_count: 0,
            restart_count: 0,
            probe_healthy: None,
            probe_detail: None,
            lan_active: false,
            lan_url: None,
            active_url: None,
            active_port: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StyledSpan {
    pub text: String,
    #[serde(default)]
    pub fg: Option<RgbColor>,
    #[serde(default)]
    pub bg: Option<RgbColor>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub dim: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    pub timestamp: DateTime<Utc>,
    pub service_id: String,
    pub service_name: String,
    pub stream: LogStream,
    /// Secret-redacted plain text (ANSI stripped).
    pub plain: String,
    /// Secret-redacted ANSI-parsed spans for rich rendering.
    pub spans: Vec<StyledSpan>,
}

/// Output drawer state for custom action executions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionExecution {
    pub run_id: String,
    pub action_id: String,
    pub action_name: String,
    pub project_id: Option<String>,
    pub command_display: String,
    pub status: ActionStatus,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    pub output_lines: Vec<LogEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Masked view of an `.env` key-value entry for safe UI display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvEntryView {
    pub key: String,
    pub is_secret: bool,
    /// Masked representation (e.g., `••••••••`). Never logged.
    pub masked_value: String,
    /// Raw value kept only for explicit in-UI temporary reveal or spawning.
    #[serde(skip_serializing)]
    pub raw_value: String,
    pub source_file: PathBuf,
}
