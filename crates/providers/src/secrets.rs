//! Secure credential storage via the OS keychain.
//!
//! API keys are stored with the `keyring` crate (macOS Keychain, Windows
//! Credential Manager, Linux Secret Service). They are never written to the
//! settings file, logs, or history.

use opendive_common::{AppError, Result};
use tracing::warn;

const SERVICE: &str = "opendive";

/// In-memory fallback used when no secret service is available (e.g. headless
/// Linux CI). Keys stored this way live only for the process lifetime.
static FALLBACK: parking_lot::Mutex<Option<std::collections::HashMap<String, String>>> =
    parking_lot::Mutex::new(None);

fn fallback_map() -> &'static parking_lot::Mutex<Option<std::collections::HashMap<String, String>>>
{
    &FALLBACK
}

/// Store an API key for a provider id.
pub fn store_key(provider_id: &str, key: &str) -> Result<()> {
    let entry = keyring::Entry::new(SERVICE, provider_id)
        .map_err(|e| AppError::Storage(format!("keyring init: {e}")))?;
    match entry.set_password(key) {
        Ok(()) => Ok(()),
        Err(e) => {
            warn!("keyring unavailable ({e}); using in-memory credential store");
            let mut map = fallback_map().lock();
            let map = map.get_or_insert_with(Default::default);
            map.insert(provider_id.to_string(), key.to_string());
            Ok(())
        }
    }
}

/// Retrieve an API key. Returns None if absent.
pub fn get_key(provider_id: &str) -> Option<String> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, provider_id) {
        match entry.get_password() {
            Ok(k) => return Some(k),
            Err(keyring::Error::NoEntry) => {}
            Err(_) => {}
        }
    }
    fallback_map().lock().as_ref()?.get(provider_id).cloned()
}

/// Delete a stored key.
pub fn delete_key(provider_id: &str) -> Result<()> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, provider_id) {
        let _ = entry.delete_credential();
    }
    if let Some(map) = fallback_map().lock().as_mut() {
        map.remove(provider_id);
    }
    Ok(())
}

/// Mask a key for display: "sk-...wxyz".
pub fn mask_key(key: &str) -> String {
    if key.len() <= 8 {
        return "••••••••".into();
    }
    format!("{}…{}", &key[..4], &key[key.len() - 4..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_short() {
        assert_eq!(mask_key("abc"), "••••••••");
        assert_eq!(mask_key("sk-abcdefghijklmnop"), "sk-a…mnop");
    }
}
