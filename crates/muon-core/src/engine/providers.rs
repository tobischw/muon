//! Model providers: keys, installing and removing provider files, keeping
//! model lists fresh, and choosing the default model.

use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};

use super::{Engine, Inner, settings};
use crate::extensions::ExtensionProvider;
use crate::protocol::{AgentOptions, EngineEvent, Project, ProviderSummary};
use crate::provider::{ListedModel, PROVIDER_TEMPLATE, Registry, Sources, parse_definition};
use crate::store::Store;

/// Providers from the globally active extensions, overridden by the user's files.
pub(super) fn load_registry(store: &Store, contributed: &[ExtensionProvider]) -> Registry {
    let config = store.config();
    let cached = |id: &str| store.model_cache::<Vec<ListedModel>>(id);
    let registry = Registry::load(&Sources {
        contributed,
        user_dir: &store.providers_dir(),
        keys: &config.api_keys,
        cached_models: &cached,
    });
    // Keys named by provider files stay out of child processes too.
    crate::child_env::note_key_vars(registry.key_vars());
    registry
}

impl Inner {
    pub(super) fn providers(&self) -> Arc<Registry> {
        self.providers.read().expect("providers lock").clone()
    }

    /// Rebuild the registry from disk (files, keys, cached lists) and the
    /// active extensions.
    pub(super) fn reload_providers(&self) {
        let contributed = self.extensions().effective(None);
        let registry = load_registry(&self.store, contributed.providers());
        *self.providers.write().expect("providers lock") = Arc::new(registry);
        self.models_changed();
    }

    fn models_changed(&self) {
        let registry = self.providers();
        self.emitter.engine_event(EngineEvent::ModelsChanged {
            providers: registry.summaries(),
            models: registry.models(),
        });
    }

    /// Fetch model lists in the background, for every provider that can be
    /// listed or just `only`. Failures keep the cached list.
    pub(super) fn refresh_models(self: &Arc<Self>, only: Option<&str>) {
        for (id, provider) in self.providers().listable(only) {
            let inner = Arc::downgrade(self);
            self.runtime.spawn(async move {
                let listed = match provider.list_models().await {
                    Ok(listed) => listed,
                    Err(e) => {
                        tracing::info!("couldn't list {id}'s models: {e}");
                        return;
                    }
                };
                let Some(inner) = inner.upgrade() else { return };
                if let Err(e) = inner.store.save_model_cache(&id, &listed) {
                    tracing::warn!("couldn't cache {id}'s models: {e:#}");
                }
                {
                    let mut providers = inner.providers.write().expect("providers lock");
                    *providers = Arc::new(providers.with_models(&id, listed));
                }
                inner.models_changed();
            });
        }
    }

    /// Options for new threads. The default model setting is used when a
    /// provider lists it; otherwise (empty, or a model no list has) the
    /// first usable provider's preferred model.
    pub(super) fn default_options(&self) -> AgentOptions {
        let mut options = settings::defaults(&self.prefs());
        let registry = self.providers();
        options.model = registry
            .qualify(&options.model)
            .or_else(|| registry.default_model())
            .unwrap_or(options.model);
        options
    }

    /// Options for new threads in `project`: the global defaults, with the
    /// project's default model while its provider can be used.
    pub(super) fn project_options(&self, project: &Project) -> AgentOptions {
        let mut options = self.default_options();
        if let Some(model) = &project.default_model
            && self.providers().usable(model)
        {
            options.model = model.clone();
        }
        options
    }
}

impl Engine {
    pub fn providers(&self) -> Vec<ProviderSummary> {
        self.inner.providers().summaries()
    }

    /// Save a provider's key, for that provider of that extension only; an
    /// empty key removes it.
    pub fn set_provider_key(&self, provider_id: &str, key: &str) -> Result<()> {
        let Some(slot) = self.inner.providers().key_slot(provider_id) else {
            bail!("There's no provider \"{provider_id}\"");
        };
        self.inner.store.update_config(|config| match key.trim() {
            "" => config.api_keys.remove(&slot),
            key => config.api_keys.insert(slot, key.to_owned()),
        })?;
        self.inner.reload_providers();
        self.inner.refresh_models(Some(provider_id));
        Ok(())
    }

    /// Validate a provider definition and save it as
    /// `~/.muon/providers/<id>.json`, replacing any file of that id.
    pub fn install_provider(&self, json: &str) -> Result<ProviderSummary> {
        let def = parse_definition(json).map_err(|e| anyhow!("Invalid provider: {e}"))?;
        let dir = self.inner.store.providers_dir();
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("Cannot create {}", dir.display()))?;
        let path = dir.join(format!("{}.json", def.id));
        std::fs::write(&path, json).with_context(|| format!("Cannot write {}", path.display()))?;
        self.inner.reload_providers();
        self.inner.refresh_models(Some(&def.id));
        self.inner
            .providers()
            .summary(&def.id)
            .ok_or_else(|| anyhow!("The provider \"{}\" didn't load", def.id))
    }

    /// Delete a user's provider file. Removing an override brings back the
    /// extension's provider; extension providers themselves can't be removed.
    pub fn remove_provider(&self, id: &str) -> Result<()> {
        let registry = self.inner.providers();
        let path = match registry.file(id) {
            None => bail!("There's no provider \"{id}\""),
            Some((None, Some(extension))) => {
                bail!(
                    "\"{id}\" comes from the {extension} extension; disable the extension instead"
                )
            }
            Some((None, None)) => bail!("\"{id}\" can't be removed"),
            Some((Some(path), _)) => path.to_owned(),
        };
        std::fs::remove_file(&path).with_context(|| format!("Cannot delete {}", path.display()))?;
        self.inner.reload_providers();
        self.inner.refresh_models(Some(id));
        Ok(())
    }

    /// Re-read every provider file and fetch fresh model lists.
    pub fn reload_providers(&self) -> Vec<ProviderSummary> {
        self.inner.reload_providers();
        self.inner.refresh_models(None);
        self.providers()
    }

    pub fn providers_dir(&self) -> String {
        self.inner
            .store
            .providers_dir()
            .to_string_lossy()
            .into_owned()
    }

    /// An example definition for the "Add provider" editor.
    pub fn provider_template(&self) -> String {
        PROVIDER_TEMPLATE.to_owned()
    }
}
