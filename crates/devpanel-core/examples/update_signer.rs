//! Pure-Rust Ed25519 release signing & manifest generator for DevPanel updates.
//!
//! Usage:
//!   cargo run -p devpanel-core --example update_signer -- keygen
//!   cargo run -p devpanel-core --example update_signer -- sign <manifest.json> <privkey_hex_env>
//!
//! Signing reads the private key from `DEVPANEL_UPDATE_SIGNING_KEY` (never argv/files).

use ed25519_dalek::{Signer, SigningKey};
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("keygen") => {
            let mut rng = rand::rng();
            let signing_key = SigningKey::generate(&mut rng);
            let pub_hex = hex::encode(signing_key.verifying_key().to_bytes());
            let priv_hex = hex::encode(signing_key.to_bytes());
            println!("PUBLIC KEY (commit to OFFICIAL_UPDATE_PUBKEY_HEX):");
            println!("{pub_hex}");
            println!("\nPRIVATE KEY (store ONLY in GitHub Secret DEVPANEL_UPDATE_SIGNING_KEY):");
            println!("{priv_hex}");
        }
        Some("sign") => {
            let manifest_path = PathBuf::from(
                args.get(2)
                    .ok_or("Usage: update_signer sign <manifest.json>")?,
            );
            let priv_hex = std::env::var("DEVPANEL_UPDATE_SIGNING_KEY")
                .map_err(|_| "Set DEVPANEL_UPDATE_SIGNING_KEY environment variable")?;
            let raw_priv = hex::decode(priv_hex.trim())?;
            let arr: [u8; 32] = raw_priv
                .try_into()
                .map_err(|_| "Private key must be 32 bytes (64 hex chars)")?;
            let signing_key = SigningKey::from_bytes(&arr);
            let bytes = fs::read(&manifest_path)?;
            let sig = signing_key.sign(&bytes);
            let sig_path = PathBuf::from(format!("{}.sig", manifest_path.display()));
            fs::write(&sig_path, format!("{}\n", hex::encode(sig.to_bytes())))?;
            println!(
                "Signed {} -> {}",
                manifest_path.display(),
                sig_path.display()
            );
        }
        _ => {
            eprintln!("Usage:");
            eprintln!("  update_signer keygen");
            eprintln!("  DEVPANEL_UPDATE_SIGNING_KEY=... update_signer sign <manifest.json>");
            std::process::exit(1);
        }
    }
    Ok(())
}
