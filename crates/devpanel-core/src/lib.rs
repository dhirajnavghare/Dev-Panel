//! DevPanel headless core library.
//!
//! Provides configuration management with versioned migrations, security
//! controls, stack detection, process-group supervision with macOS PID-reuse
//! protection, ANSI log parsing, system service & LaunchAgent control,
//! dependency DAG ordering, native macOS port discovery, Docker daemon
//! detection, opt-in in-memory shell history discovery, runtime version
//! resolution, LAN QR exposure management, local UDS IPC, and feature modules.

pub mod apps;
pub mod audit;
pub mod clipboard;
pub mod config;
pub mod detect;
pub mod doctor;
pub mod env_manager;
pub mod error;
pub mod expo;
pub mod file_utils;
pub mod files;
pub mod fuzzy;
pub mod history;
pub mod ipc;
pub mod keychain;
pub mod lan;
pub mod macos_native;
pub mod models;
pub mod modules;
pub mod permissions;
pub mod process;
pub mod processes;
pub mod runtime;
pub mod runtimes;
pub mod security;
pub mod shell_env;
pub mod shortcuts;
pub mod stack_workbench;
pub mod storage;
pub mod system;
pub mod system_utils;
pub mod updater;
pub mod workspaces;

pub use error::{DevPanelError, Result};
pub use models::SCHEMA_VERSION;
