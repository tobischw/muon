//! This install's own Chamber keys, kept in `config.json` (docs/multiplayer/protocol.md §2.1).

use anyhow::Result;

use super::keys::{KeyPair, KeyRole};
use crate::store::Store;

/// This install's `role` key from `config.json`, made and saved on first use.
pub fn load_or_create(store: &Store, role: KeyRole) -> Result<KeyPair> {
    if let Some(saved) = store.config().chamber_keys.get(role.name()) {
        return KeyPair::from_secret(saved);
    }
    store.update_config(|config| {
        // Another caller may have made it meanwhile; the first one wins.
        if let Some(saved) = config.chamber_keys.get(role.name()) {
            return KeyPair::from_secret(saved);
        }
        let fresh = KeyPair::generate()?;
        config
            .chamber_keys
            .insert(role.name().into(), fresh.to_secret());
        Ok(fresh)
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_made_once_and_kept_in_config() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let host = load_or_create(&store, KeyRole::Host).unwrap();
        let device = load_or_create(&store, KeyRole::Device).unwrap();
        assert_ne!(host.public(), device.public());
        let again = load_or_create(&store, KeyRole::Host).unwrap();
        assert_eq!(host.public(), again.public());
    }
}
