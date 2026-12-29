//! Native macOS Keychain Services integration (`security-framework`).
//!
//! Stores secrets directly inside the user's encrypted login Keychain under service
//! `"com.devpanel.app"` — in-process via Apple's `Security.framework` with zero CLI
//! spawning and zero secret exposure in `ps` / argv.

use crate::error::{DevPanelError, Result};

pub const KEYCHAIN_SERVICE: &str = "com.devpanel.app";

/// Stores or replaces a secret in the macOS login Keychain.
pub fn store_secret(account: &str, secret: &str) -> Result<()> {
    validate_account(account)?;
    #[cfg(target_os = "macos")]
    {
        security_framework::passwords::set_generic_password(
            KEYCHAIN_SERVICE,
            account,
            secret.as_bytes(),
        )
        .map_err(|e| DevPanelError::Security(format!("Keychain write failed: {e}")))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = secret;
        Err(DevPanelError::Security(
            "Keychain is only available on macOS".into(),
        ))
    }
}

/// Reads a secret from the macOS login Keychain, returning `Ok(None)` if not present.
pub fn read_secret(account: &str) -> Result<Option<String>> {
    validate_account(account)?;
    #[cfg(target_os = "macos")]
    {
        match security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, account) {
            Ok(bytes) => {
                let s = String::from_utf8(bytes).map_err(|_| {
                    DevPanelError::Security("Keychain entry is not valid UTF-8".into())
                })?;
                Ok(Some(s))
            }
            Err(e) if e.code() == -25300 /* errSecItemNotFound */ => Ok(None),
            Err(e) => Err(DevPanelError::Security(format!("Keychain read failed: {e}"))),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(None)
    }
}

/// Deletes a secret from the macOS login Keychain if it exists.
pub fn delete_secret(account: &str) -> Result<()> {
    validate_account(account)?;
    #[cfg(target_os = "macos")]
    {
        match security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 /* errSecItemNotFound */ => Ok(()),
            Err(e) => Err(DevPanelError::Security(format!("Keychain delete failed: {e}"))),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// Returns `true` if a Keychain item exists for `account` without leaking its value.
pub fn has_secret(account: &str) -> bool {
    read_secret(account).ok().flatten().is_some()
}

fn validate_account(account: &str) -> Result<()> {
    if account.trim().is_empty() || account.contains('\0') {
        return Err(DevPanelError::Validation(
            "Keychain account identifier cannot be empty".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_empty_and_null_account_names() {
        assert!(store_secret("", "x").is_err());
        assert!(read_secret("bad\0id").is_err());
        assert!(delete_secret("   ").is_err());
    }
}
