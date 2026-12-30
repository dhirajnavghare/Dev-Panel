pub mod migrations;

use crate::error::{DevPanelError, Result};
use crate::models::{
    AppConfig, CustomActionsConfig, CustomDetectorsConfig, ProfilesConfig, ProjectsConfig,
    RuntimeState, SCHEMA_VERSION, SystemServicesConfig,
};
use directories::BaseDirs;
use migrations::{builtin_migrations, migrate_toml_text, write_backup_file};
use rand::Rng;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Environment variable overriding both config and data directories.
pub const CONFIG_DIR_ENV: &str = "DEVPANEL_CONFIG_DIR";

/// Resolved filesystem paths for DevPanel configuration and runtime state.
#[derive(Debug, Clone)]
pub struct AppPaths {
    /// `~/.config/devpanel/` (or `$DEVPANEL_CONFIG_DIR`)
    pub config_dir: PathBuf,
    /// `~/Library/Application Support/DevPanel/` (or `$DEVPANEL_CONFIG_DIR/data`)
    pub data_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub config_file: PathBuf,
    pub projects_file: PathBuf,
    pub profiles_file: PathBuf,
    pub workspaces_file: PathBuf,
    pub env_overrides_file: PathBuf,
    pub clipboard_file: PathBuf,
    pub detectors_file: PathBuf,
    pub services_file: PathBuf,
    pub actions_file: PathBuf,
    pub state_file: PathBuf,
    pub audit_log_file: PathBuf,
    pub mcp_token_file: PathBuf,
    pub socket_path: PathBuf,
}

impl AppPaths {
    /// Resolves default macOS paths, honoring `DEVPANEL_CONFIG_DIR`.
    pub fn resolve() -> Result<Self> {
        if let Ok(override_dir) = std::env::var(CONFIG_DIR_ENV)
            && !override_dir.trim().is_empty()
        {
            let root = PathBuf::from(override_dir);
            return Ok(Self::from_override_root(root));
        }
        let base = BaseDirs::new()
            .ok_or_else(|| DevPanelError::Config("Could not determine home directory".into()))?;
        let config_dir = base.home_dir().join(".config").join("devpanel");
        #[cfg(target_os = "macos")]
        let data_dir = base
            .home_dir()
            .join("Library")
            .join("Application Support")
            .join("DevPanel");
        #[cfg(not(target_os = "macos"))]
        let data_dir = base.data_dir().join("devpanel");

        Ok(Self::from_dirs(config_dir, data_dir))
    }

    pub fn from_override_root(root: PathBuf) -> Self {
        let data_dir = root.join("data");
        Self::from_dirs(root, data_dir)
    }

    pub fn from_dirs(config_dir: PathBuf, data_dir: PathBuf) -> Self {
        let backups_dir = data_dir.join("backups");
        // macOS `sun_path` limit is 104 bytes; keep socket path concise.
        let preferred_sock = data_dir.join("devpanel.sock");
        let socket_path = if preferred_sock.to_string_lossy().len() < 100 {
            preferred_sock
        } else {
            config_dir.join("devpanel.sock")
        };

        Self {
            config_file: config_dir.join("config.toml"),
            projects_file: config_dir.join("projects.toml"),
            profiles_file: config_dir.join("profiles.toml"),
            workspaces_file: config_dir.join("workspaces.toml"),
            env_overrides_file: config_dir.join("env_overrides.toml"),
            clipboard_file: data_dir.join("clipboard_history.json"),
            detectors_file: config_dir.join("detectors.toml"),
            services_file: config_dir.join("services.toml"),
            actions_file: config_dir.join("actions.toml"),
            mcp_token_file: config_dir.join("mcp_token"),
            state_file: data_dir.join("state.json"),
            audit_log_file: data_dir.join("audit.log"),
            backups_dir,
            socket_path,
            config_dir,
            data_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [&self.config_dir, &self.data_dir, &self.backups_dir] {
            fs::create_dir_all(dir).map_err(|source| DevPanelError::IoPath {
                path: dir.clone(),
                source,
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| {
                    DevPanelError::IoPath {
                        path: dir.clone(),
                        source,
                    }
                })?;
            }
        }
        Ok(())
    }
}

/// Non-fatal recovery or migration warning reported during config load.
#[derive(Debug, Clone)]
pub struct ConfigNotice {
    pub file: PathBuf,
    pub message: String,
    pub backup_path: Option<PathBuf>,
}

/// Loaded configuration bundle in memory.
#[derive(Debug, Clone, Default)]
pub struct ConfigBundle {
    pub app: AppConfig,
    pub projects: ProjectsConfig,
    pub profiles: ProfilesConfig,
    pub detectors: CustomDetectorsConfig,
    pub system_services: SystemServicesConfig,
    pub actions: CustomActionsConfig,
    pub notices: Vec<ConfigNotice>,
}

/// Manages versioned TOML configuration, atomic writes, backups, validation, and recovery.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    pub paths: AppPaths,
}

impl ConfigStore {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    pub fn open_default() -> Result<Self> {
        let paths = AppPaths::resolve()?;
        paths.ensure_dirs()?;
        Ok(Self { paths })
    }

    pub fn load_all(&self) -> Result<ConfigBundle> {
        self.paths.ensure_dirs()?;
        let mut notices = Vec::new();

        let app =
            self.load_or_init_toml(&self.paths.config_file, AppConfig::default, &mut notices)?;
        let projects = self.load_or_init_toml(
            &self.paths.projects_file,
            ProjectsConfig::default,
            &mut notices,
        )?;
        let profiles = self.load_or_init_toml(
            &self.paths.profiles_file,
            ProfilesConfig::default,
            &mut notices,
        )?;
        let detectors = self.load_or_init_toml(
            &self.paths.detectors_file,
            CustomDetectorsConfig::default,
            &mut notices,
        )?;
        let system_services = self.load_or_init_toml(
            &self.paths.services_file,
            SystemServicesConfig::default,
            &mut notices,
        )?;
        let actions = self.load_or_init_toml(
            &self.paths.actions_file,
            CustomActionsConfig::default,
            &mut notices,
        )?;

        validate_app_config(&app)?;
        validate_projects_config(&projects)?;
        validate_profiles_config(&profiles)?;

        Ok(ConfigBundle {
            app,
            projects,
            profiles,
            detectors,
            system_services,
            actions,
            notices,
        })
    }

    fn load_or_init_toml<T, F>(
        &self,
        path: &Path,
        default_fn: F,
        notices: &mut Vec<ConfigNotice>,
    ) -> Result<T>
    where
        T: Serialize + DeserializeOwned,
        F: FnOnce() -> T,
    {
        if !path.exists() {
            let value = default_fn();
            self.save_toml_atomic(path, &value, false)?;
            return Ok(value);
        }

        let raw = fs::read_to_string(path).map_err(|source| DevPanelError::IoPath {
            path: path.to_owned(),
            source,
        })?;

        let steps = builtin_migrations();
        match migrate_toml_text(path, &raw, &self.paths.backups_dir, &steps) {
            Ok((table, outcome)) => {
                let parsed: T = match toml::Value::Table(table).try_into() {
                    Ok(v) => v,
                    Err(e) => {
                        let backup =
                            write_backup_file(path, &raw, &self.paths.backups_dir, "corrupt").ok();
                        notices.push(ConfigNotice {
                            file: path.to_owned(),
                            message: format!(
                                "Recovered from invalid config schema ({e}); defaults loaded and original backed up."
                            ),
                            backup_path: backup,
                        });
                        let fallback = default_fn();
                        self.save_toml_atomic(path, &fallback, false)?;
                        return Ok(fallback);
                    }
                };
                if outcome.migrated {
                    self.save_toml_atomic(path, &parsed, false)?;
                    notices.push(ConfigNotice {
                        file: path.to_owned(),
                        message: format!(
                            "Migrated schema v{} -> v{}: {}",
                            outcome.original_version,
                            outcome.final_version,
                            outcome.applied_descriptions.join("; ")
                        ),
                        backup_path: outcome.backup_path,
                    });
                }
                Ok(parsed)
            }
            Err(DevPanelError::UnsupportedSchemaVersion {
                found,
                max_supported,
                ..
            }) => Err(DevPanelError::UnsupportedSchemaVersion {
                path: path.to_owned(),
                found,
                max_supported,
            }),
            Err(e) => {
                let backup = write_backup_file(path, &raw, &self.paths.backups_dir, "corrupt").ok();
                notices.push(ConfigNotice {
                    file: path.to_owned(),
                    message: format!(
                        "Recovered from corrupted TOML ({e}); defaults loaded and original backed up."
                    ),
                    backup_path: backup,
                });
                let fallback = default_fn();
                self.save_toml_atomic(path, &fallback, false)?;
                Ok(fallback)
            }
        }
    }

    pub fn save_app(&self, cfg: &AppConfig) -> Result<()> {
        validate_app_config(cfg)?;
        self.save_toml_atomic(&self.paths.config_file, cfg, true)
    }

    pub fn save_projects(&self, cfg: &ProjectsConfig) -> Result<()> {
        validate_projects_config(cfg)?;
        self.save_toml_atomic(&self.paths.projects_file, cfg, true)
    }

    pub fn save_profiles(&self, cfg: &ProfilesConfig) -> Result<()> {
        validate_profiles_config(cfg)?;
        self.save_toml_atomic(&self.paths.profiles_file, cfg, true)
    }

    pub fn save_detectors(&self, cfg: &CustomDetectorsConfig) -> Result<()> {
        self.save_toml_atomic(&self.paths.detectors_file, cfg, true)
    }

    pub fn save_system_services(&self, cfg: &SystemServicesConfig) -> Result<()> {
        self.save_toml_atomic(&self.paths.services_file, cfg, true)
    }

    pub fn save_actions(&self, cfg: &CustomActionsConfig) -> Result<()> {
        self.save_toml_atomic(&self.paths.actions_file, cfg, true)
    }

    pub fn load_state(&self) -> Result<RuntimeState> {
        if !self.paths.state_file.exists() {
            return Ok(RuntimeState::default());
        }
        let raw =
            fs::read_to_string(&self.paths.state_file).map_err(|source| DevPanelError::IoPath {
                path: self.paths.state_file.clone(),
                source,
            })?;
        match serde_json::from_str::<RuntimeState>(&raw) {
            Ok(state) => Ok(state),
            Err(e) => {
                let _ = write_backup_file(
                    &self.paths.state_file,
                    &raw,
                    &self.paths.backups_dir,
                    "corrupt_state",
                );
                tracing::warn!("Corrupted state.json ({e}); starting with clean runtime state");
                Ok(RuntimeState::default())
            }
        }
    }

    pub fn save_state(&self, state: &RuntimeState) -> Result<()> {
        let json = serde_json::to_string_pretty(state)
            .map_err(|e| DevPanelError::Serialization(e.to_string()))?;
        atomic_write_file(&self.paths.state_file, json.as_bytes(), 0o600)
    }

    /// Loads or generates the per-install 256-bit hex MCP bearer token (mode `0600`).
    pub fn load_or_create_mcp_token(&self) -> Result<String> {
        self.paths.ensure_dirs()?;
        if self.paths.mcp_token_file.exists() {
            let token = fs::read_to_string(&self.paths.mcp_token_file)
                .map_err(|source| DevPanelError::IoPath {
                    path: self.paths.mcp_token_file.clone(),
                    source,
                })?
                .trim()
                .to_string();
            if token.len() >= 32 && token.chars().all(|c| c.is_ascii_hexdigit()) {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(
                        &self.paths.mcp_token_file,
                        fs::Permissions::from_mode(0o600),
                    );
                }
                return Ok(token);
            }
        }
        self.rotate_mcp_token()
    }

    /// Generates and persists a fresh 256-bit random bearer token for MCP Streamable HTTP.
    pub fn rotate_mcp_token(&self) -> Result<String> {
        self.paths.ensure_dirs()?;
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        let token = hex::encode(bytes);
        atomic_write_file(
            &self.paths.mcp_token_file,
            format!("{token}\n").as_bytes(),
            0o600,
        )?;
        Ok(token)
    }

    /// Lists timestamped backups available in `backups_dir`.
    pub fn list_backups(&self) -> Vec<PathBuf> {
        let mut items = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.paths.backups_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    items.push(path);
                }
            }
        }
        items.sort();
        items.reverse();
        items
    }

    /// Safely restores a timestamped TOML backup into its matching config file.
    ///
    /// SECURITY: Verifies the backup resides strictly inside `backups_dir`, parses as valid TOML
    /// matching its target schema, and creates a `pre_restore` backup of the live file first.
    pub fn restore_backup(&self, backup_path: &Path) -> Result<PathBuf> {
        let safe_backup = crate::security::path_safety::resolve_within_root(
            &self.paths.backups_dir,
            backup_path,
        )?;
        let fname = safe_backup
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| DevPanelError::Validation("Invalid backup filename".into()))?;
        let stem = fname.split('.').next().unwrap_or("");
        let target = match stem {
            "config" => self.paths.config_file.clone(),
            "projects" => self.paths.projects_file.clone(),
            "profiles" => self.paths.profiles_file.clone(),
            "detectors" => self.paths.detectors_file.clone(),
            "services" => self.paths.services_file.clone(),
            "actions" => self.paths.actions_file.clone(),
            other => {
                return Err(DevPanelError::Validation(format!(
                    "Unrecognized backup config stem '{other}'"
                )));
            }
        };

        let raw = fs::read_to_string(&safe_backup).map_err(|source| DevPanelError::IoPath {
            path: safe_backup.clone(),
            source,
        })?;
        // Migrate older schema backups before validating and writing.
        let (table, _) = crate::config::migrations::migrate_toml_text(
            &target,
            &raw,
            &self.paths.backups_dir,
            &crate::config::migrations::builtin_migrations(),
        )?;
        let raw = toml::to_string_pretty(&table)
            .map_err(|e| DevPanelError::Config(format!("Backup serialize failed: {e}")))?;
        // Ensure valid TOML and validate target schema before touching live file.
        match stem {
            "config" => {
                let parsed: AppConfig = toml::from_str(&raw)
                    .map_err(|e| DevPanelError::Config(format!("Backup invalid: {e}")))?;
                validate_app_config(&parsed)?;
            }
            "projects" => {
                let parsed: ProjectsConfig = toml::from_str(&raw)
                    .map_err(|e| DevPanelError::Config(format!("Backup invalid: {e}")))?;
                validate_projects_config(&parsed)?;
            }
            "profiles" => {
                let parsed: ProfilesConfig = toml::from_str(&raw)
                    .map_err(|e| DevPanelError::Config(format!("Backup invalid: {e}")))?;
                validate_profiles_config(&parsed)?;
            }
            _ => {
                let _: toml::Table = raw
                    .parse()
                    .map_err(|e| DevPanelError::Config(format!("Backup TOML invalid: {e}")))?;
            }
        }

        if target.exists()
            && let Ok(current) = fs::read_to_string(&target)
        {
            let _ = write_backup_file(&target, &current, &self.paths.backups_dir, "pre_restore");
        }
        atomic_write_file(&target, raw.as_bytes(), 0o600)?;
        Ok(target)
    }

    fn save_toml_atomic<T: Serialize>(
        &self,
        path: &Path,
        value: &T,
        backup_existing: bool,
    ) -> Result<()> {
        self.paths.ensure_dirs()?;
        if backup_existing
            && path.exists()
            && let Ok(existing) = fs::read_to_string(path)
        {
            let _ = write_backup_file(path, &existing, &self.paths.backups_dir, "bak");
            self.prune_old_backups(10);
        }
        let body = toml::to_string_pretty(value)
            .map_err(|e| DevPanelError::Serialization(format!("TOML encode failed: {e}")))?;
        atomic_write_file(path, body.as_bytes(), 0o600)
    }

    fn prune_old_backups(&self, keep_per_stem: usize) {
        let mut by_stem: std::collections::BTreeMap<String, Vec<PathBuf>> =
            std::collections::BTreeMap::new();
        for p in self.list_backups() {
            let stem = p
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.split('.').next())
                .unwrap_or("other")
                .to_string();
            by_stem.entry(stem).or_default().push(p);
        }
        let per_stem = keep_per_stem.max(5);
        for (_, mut items) in by_stem {
            items.sort_by_key(|p| {
                std::cmp::Reverse(
                    fs::metadata(p)
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
                )
            });
            if items.len() > per_stem {
                for stale in &items[per_stem..] {
                    let _ = fs::remove_file(stale);
                }
            }
        }
    }
}

/// Writes `content` to a sibling temp file, fsyncs, sets `mode`, and atomically renames.
pub fn atomic_write_file(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| DevPanelError::Config(format!("Path has no parent: {}", path.display())))?;
    fs::create_dir_all(parent).map_err(|source| DevPanelError::IoPath {
        path: parent.to_owned(),
        source,
    })?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_path = parent.join(format!(
        ".{file_name}.tmp.{}",
        uuid::Uuid::new_v4().simple()
    ));

    {
        let mut tmp = File::create(&tmp_path).map_err(|source| DevPanelError::IoPath {
            path: tmp_path.clone(),
            source,
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(mode)).map_err(|source| {
                DevPanelError::IoPath {
                    path: tmp_path.clone(),
                    source,
                }
            })?;
        }
        tmp.write_all(content)
            .and_then(|()| tmp.sync_all())
            .map_err(|source| DevPanelError::IoPath {
                path: tmp_path.clone(),
                source,
            })?;
    }

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        DevPanelError::IoPath {
            path: path.to_owned(),
            source,
        }
    })?;

    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

pub fn validate_app_config(cfg: &AppConfig) -> Result<()> {
    if cfg.schema_version != SCHEMA_VERSION {
        return Err(DevPanelError::Validation(format!(
            "Unsupported app config schema_version {} (expected {SCHEMA_VERSION})",
            cfg.schema_version
        )));
    }
    if cfg.general.log_buffer_lines < 100 || cfg.general.log_buffer_lines > 200_000 {
        return Err(DevPanelError::Validation(
            "log_buffer_lines must be between 100 and 200000".into(),
        ));
    }
    if cfg.general.stop_grace_period_ms < 250 || cfg.general.stop_grace_period_ms > 60_000 {
        return Err(DevPanelError::Validation(
            "stop_grace_period_ms must be between 250 and 60000".into(),
        ));
    }
    if cfg.mcp.http_port == 0 {
        return Err(DevPanelError::Validation(
            "mcp.http_port must be between 1 and 65535".into(),
        ));
    }
    if cfg.mcp.max_log_lines == 0 || cfg.mcp.max_log_lines > 2_000 {
        return Err(DevPanelError::Validation(
            "mcp.max_log_lines must be between 1 and 2000".into(),
        ));
    }
    if cfg.crash_recovery.multiplier < 1.0 || cfg.crash_recovery.multiplier > 10.0 {
        return Err(DevPanelError::Validation(
            "crash_recovery.multiplier must be between 1.0 and 10.0".into(),
        ));
    }
    Ok(())
}

pub fn validate_projects_config(cfg: &ProjectsConfig) -> Result<()> {
    let mut project_ids = std::collections::HashSet::new();
    let mut service_ids = std::collections::HashSet::new();

    for project in &cfg.projects {
        if project.id.trim().is_empty() {
            return Err(DevPanelError::Validation(
                "Project id cannot be empty".into(),
            ));
        }
        if !project_ids.insert(project.id.clone()) {
            return Err(DevPanelError::Validation(format!(
                "Duplicate project id '{}'",
                project.id
            )));
        }
        for svc in &project.services {
            if svc.id.trim().is_empty() {
                return Err(DevPanelError::Validation(format!(
                    "Service id cannot be empty in project '{}'",
                    project.name
                )));
            }
            if !service_ids.insert(svc.id.clone()) {
                return Err(DevPanelError::Validation(format!(
                    "Duplicate service id '{}'",
                    svc.id
                )));
            }
            if svc.command.trim().is_empty() {
                return Err(DevPanelError::Validation(format!(
                    "Service '{}' command cannot be empty",
                    svc.name
                )));
            }
            if let Some(port) = svc.port
                && port == 0
            {
                return Err(DevPanelError::Validation(format!(
                    "Service '{}' port cannot be 0",
                    svc.name
                )));
            }
        }
    }
    Ok(())
}

pub fn validate_profiles_config(cfg: &ProfilesConfig) -> Result<()> {
    let mut group_ids = std::collections::HashSet::new();
    for g in &cfg.groups {
        if g.id.trim().is_empty() || !group_ids.insert(g.id.clone()) {
            return Err(DevPanelError::Validation(format!(
                "Invalid or duplicate group id '{}'",
                g.id
            )));
        }
    }
    let mut profile_ids = std::collections::HashSet::new();
    for p in &cfg.profiles {
        if p.id.trim().is_empty() || !profile_ids.insert(p.id.clone()) {
            return Err(DevPanelError::Validation(format!(
                "Invalid or duplicate profile id '{}'",
                p.id
            )));
        }
    }
    Ok(())
}
