use anyhow::{Context, Result};
use std::collections::HashMap;

use crate::APP_ID;

/// Secret storage backed by Linux Secret Service (GNOME Keyring / KWallet) via `oo7`.
/// Secrets are never persisted to plaintext RON config files.
pub struct SecretStore {
    keyring: oo7::Keyring,
}

impl SecretStore {
    /// Connects to the default Linux Secret Service keyring.
    pub async fn connect() -> Result<Self> {
        let keyring = oo7::Keyring::new()
            .await
            .context("failed to connect to Linux Secret Service (GNOME Keyring / KWallet)")?;
        Ok(Self { keyring })
    }

    fn attributes(provider_id: &str) -> HashMap<&str, &str> {
        HashMap::from([("app", APP_ID), ("provider", provider_id)])
    }

    /// Stores or replaces a secret token/API key for `provider_id`.
    pub async fn set_secret(&self, provider_id: &str, secret: &str) -> Result<()> {
        let label = format!("Space Tether API credential ({provider_id})");
        self.keyring
            .create_item(
                &label,
                &Self::attributes(provider_id),
                secret.as_bytes(),
                true,
            )
            .await
            .with_context(|| format!("failed to store secret for provider '{provider_id}'"))?;
        Ok(())
    }

    /// Retrieves a secret token/API key for `provider_id`, if present.
    pub async fn get_secret(&self, provider_id: &str) -> Result<Option<String>> {
        let items = self
            .keyring
            .search_items(&Self::attributes(provider_id))
            .await
            .with_context(|| format!("failed to query secret for provider '{provider_id}'"))?;

        let Some(item) = items.into_iter().next() else {
            return Ok(None);
        };
        let raw = item
            .secret()
            .await
            .with_context(|| format!("failed to read secret bytes for provider '{provider_id}'"))?;
        let text = String::from_utf8(raw.as_bytes().to_vec())
            .with_context(|| format!("stored secret for '{provider_id}' is not valid UTF-8"))?;
        Ok(Some(text))
    }

    /// Deletes any stored secret for `provider_id`.
    pub async fn delete_secret(&self, provider_id: &str) -> Result<()> {
        self.keyring
            .delete(&Self::attributes(provider_id))
            .await
            .with_context(|| format!("failed to delete secret for provider '{provider_id}'"))?;
        Ok(())
    }

    /// Returns `true` if a secret is stored for `provider_id`.
    pub async fn has_secret(&self, provider_id: &str) -> Result<bool> {
        let items = self
            .keyring
            .search_items(&Self::attributes(provider_id))
            .await
            .with_context(|| format!("failed to check secret for provider '{provider_id}'"))?;
        Ok(!items.is_empty())
    }
}
