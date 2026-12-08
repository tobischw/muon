//! Model providers: keys and the commands that print them, installing and
//! removing provider files, keeping model lists fresh, and choosing the
//! default model.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use super::{Engine, Inner, settings};
use crate::key_commands::{self, KeyCommands};
use crate::preferences::{Additions, Prefs, keys};
use crate::protocol::{
    AgentOptions, EngineEvent, KeyCommandInfo, KeyStatus, Project, ProviderSummary,
};
use crate::provider::{
    ContributedProvider, DEFAULT_PROVIDER, KEY_COMMAND_TIMEOUT, ListedModel, PROVIDER_TEMPLATE,
    Registry, Sources, masked_key, parse_definition, run_key_command,
};
use crate::store::Store;

/// Providers from the globally active extensions, overridden by the user's
/// files, with their keys from config.json and the commands settings set.
pub(super) fn load_registry(
    store: &Store,
    contributed: &[ContributedProvider],
    key_commands: &KeyCommands,
) -> Registry {
    let config = store.config();
    let cached = |id: &str| store.model_cache::<Vec<ListedModel>>(id);
    // Only core settings are read here, so extensions' additions don't matter.
    let commands = key_commands.update(&store.load_prefs(&Additions::default()), store.managed());
    let registry = Registry::load(&Sources {
        contributed,
        user_dir: &store.providers_dir(),
        keys: &config.api_keys,
        commands: &commands,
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

    /// What the settings say about key commands, to tell when they change.
    pub(super) fn key_command_settings(&self) -> (BTreeMap<String, KeyCommandInfo>, Duration) {
        let loaded = self.store.load_prefs(&Additions::default());
        let configured = key_commands::configured(&loaded, self.store.managed());
        (configured, key_commands::ttl(&loaded))
    }

    /// Rebuild the registry from disk (files, keys, cached lists) and the
    /// active extensions.
    pub(super) fn reload_providers(&self) {
        let contributed = self.extensions().effective(None);
        let registry = load_registry(&self.store, contributed.providers(), &self.key_commands);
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
    /// The effort is the user's default effort, or else the model's own.
    pub(super) fn default_options(&self) -> AgentOptions {
        let prefs = self.prefs();
        let mut options = settings::defaults(&prefs);
        let registry = self.providers();
        options.model = registry
            .qualify(&options.model)
            .or_else(|| registry.default_model())
            .unwrap_or(options.model);
        self.follow_model_effort(&mut options, &prefs);
        options
    }

    /// Options for new threads in `project`: the global defaults, with the
    /// project's default model while its provider can be used (and, unless
    /// the user chose a default effort, that model's own effort).
    pub(super) fn project_options(&self, project: &Project) -> AgentOptions {
        let mut options = self.default_options();
        if let Some(model) = &project.default_model
            && self.providers().usable(model)
        {
            options.model = model.clone();
            self.follow_model_effort(&mut options, &self.prefs());
        }
        options
    }

    /// Unless the user chose a default effort, the model's own.
    fn follow_model_effort(&self, options: &mut AgentOptions, prefs: &Prefs) {
        if settings::chosen_effort(prefs).is_none() {
            let model = self.providers().model_def(&options.model);
            options.effort = settings::model_effort(model.as_ref());
        }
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

    /// Set (or, when empty, remove) the command that prints a provider's
    /// key: `auth.command` for Anthropic, its slot in `auth.commands` for the
    /// others. Refused when the organization locked it.
    pub fn set_key_command(&self, provider_id: &str, command: &str) -> Result<()> {
        let registry = self.inner.providers();
        let (Some(slot), Some(summary)) = (
            registry.key_slot(provider_id),
            registry.summary(provider_id),
        ) else {
            bail!("There's no provider \"{provider_id}\"");
        };
        if summary.key_status == KeyStatus::NotNeeded {
            bail!("{} doesn't use a key", summary.name);
        }
        let command = command.trim();
        let (key, value) = if slot == DEFAULT_PROVIDER {
            (keys::AUTH_COMMAND, Value::String(command.to_owned()))
        } else {
            let mut commands: BTreeMap<String, String> = self
                .inner
                .prefs()
                .get(keys::AUTH_COMMANDS)
                .unwrap_or_default();
            match command {
                "" => commands.remove(&slot),
                _ => commands.insert(slot, command.to_owned()),
            };
            (keys::AUTH_COMMANDS, serde_json::json!(commands))
        };
        // Emptied, the setting goes back to its default, unless the
        // organization sets one: then an explicit empty value is what
        // removes theirs here.
        let emptied = value == serde_json::json!("") || value == serde_json::json!({});
        let organizations = self.inner.store.managed().settings.contains_key(key);
        let value = (!emptied || organizations).then_some(value);
        self.set_preference(key, value)?;
        Ok(())
    }

    /// Run `command` as provider `provider_id`'s key command would run, and
    /// say what it printed only as `sk-…abcd`. Keeps nothing.
    pub async fn test_key_command(&self, provider_id: &str, command: &str) -> Result<String> {
        if self.inner.providers().summary(provider_id).is_none() {
            bail!("There's no provider \"{provider_id}\"");
        }
        let key = run_key_command(command.trim(), provider_id, KEY_COMMAND_TIMEOUT)
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(masked_key(&key))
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
