use crate::error::{DevPanelError, Result};
use crate::models::SCHEMA_VERSION;
use chrono::Utc;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A single version migration function converting TOML table state from `from_version` to `from_version + 1`.
pub struct MigrationStep {
    pub from_version: u32,
    pub to_version: u32,
    pub description: &'static str,
    pub apply: fn(&mut toml::Table) -> Result<()>,
}

/// Built-in schema migrations.
///
/// Future schema changes add a `v1 -> v2` step here without breaking existing configs.
pub fn builtin_migrations() -> Vec<MigrationStep> {
    vec![MigrationStep {
        from_version: 0,
        to_version: 1,
        description: "Add schema_version = 1 and normalize legacy top-level keys",
        apply: migrate_v0_to_v1,
    }]
}

fn migrate_v0_to_v1(table: &mut toml::Table) -> Result<()> {
    table.insert(
        "schema_version".to_string(),
        toml::Value::Integer(i64::from(SCHEMA_VERSION)),
    );
    Ok(())
}

/// Outcome of migrating a TOML document.
#[derive(Debug, Clone)]
pub struct MigrationOutcome {
    pub original_version: u32,
    pub final_version: u32,
    pub migrated: bool,
    pub applied_descriptions: Vec<&'static str>,
    pub backup_path: Option<PathBuf>,
}

/// Migrates raw TOML text to `SCHEMA_VERSION`, creating a timestamped backup before returning
/// updated TOML if a migration occurred.
pub fn migrate_toml_text(
    path: &Path,
    raw: &str,
    backup_dir: &Path,
    steps: &[MigrationStep],
) -> Result<(toml::Table, MigrationOutcome)> {
    let mut table: toml::Table = raw.parse().map_err(|e: toml::de::Error| {
        DevPanelError::Config(format!("Failed to parse {}: {e}", path.display()))
    })?;

    let original_version = match table.get("schema_version") {
        None => 0u32,
        Some(toml::Value::Integer(v)) if *v >= 0 => {
            u32::try_from(*v).map_err(|_| DevPanelError::UnsupportedSchemaVersion {
                path: path.to_owned(),
                found: u32::MAX,
                max_supported: SCHEMA_VERSION,
            })?
        }
        Some(other) => {
            return Err(DevPanelError::Config(format!(
                "Invalid schema_version type in {}: expected non-negative integer, got {other:?}",
                path.display()
            )));
        }
    };

    if original_version > SCHEMA_VERSION {
        return Err(DevPanelError::UnsupportedSchemaVersion {
            path: path.to_owned(),
            found: original_version,
            max_supported: SCHEMA_VERSION,
        });
    }

    let mut current = original_version;
    let mut applied = Vec::new();
    let mut backup_path = None;

    if current < SCHEMA_VERSION {
        backup_path = Some(write_backup_file(path, raw, backup_dir, "pre_migrate")?);
    }

    while current < SCHEMA_VERSION {
        let step = steps
            .iter()
            .find(|s| s.from_version == current && s.to_version == current + 1)
            .ok_or_else(|| {
                DevPanelError::Config(format!(
                    "Missing migration path from schema v{current} to v{} for {}",
                    current + 1,
                    path.display()
                ))
            })?;
        (step.apply)(&mut table)?;
        applied.push(step.description);
        current = step.to_version;
    }

    Ok((
        table,
        MigrationOutcome {
            original_version,
            final_version: current,
            migrated: !applied.is_empty(),
            applied_descriptions: applied,
            backup_path,
        },
    ))
}

/// Writes a timestamped backup snapshot of a file into `backup_dir`.
pub fn write_backup_file(
    original_path: &Path,
    content: &str,
    backup_dir: &Path,
    reason: &str,
) -> Result<PathBuf> {
    fs::create_dir_all(backup_dir).map_err(|source| DevPanelError::IoPath {
        path: backup_dir.to_owned(),
        source,
    })?;
    let stem = original_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("config");
    let ts = Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
    let backup_path = backup_dir.join(format!("{stem}.{reason}.{ts}.toml"));
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&backup_path)
            .map_err(|source| DevPanelError::IoPath {
                path: backup_path.clone(),
                source,
            })?
    };
    #[cfg(not(unix))]
    let mut file = File::create(&backup_path).map_err(|source| DevPanelError::IoPath {
        path: backup_path.clone(),
        source,
    })?;
    file.write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|source| DevPanelError::IoPath {
            path: backup_path.clone(),
            source,
        })?;
    Ok(backup_path)
}
