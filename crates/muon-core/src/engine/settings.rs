//! Agent defaults and preferences (settings.json).

use anyhow::{Result, anyhow, bail};
use serde_json::Value;

use super::Engine;
use crate::preferences::{self, Prefs, keys};
use crate::protocol::{
    AgentOptions, Effort, EnumOption, ModelInfo, PermissionMode, Preferences, SettingKind, Settings,
};
use crate::provider::ModelProfile;

impl Engine {
    /// Every provider's models, qualified as `provider:model`.
    pub fn models(&self) -> Vec<ModelInfo> {
        self.inner.providers().models()
    }

    pub fn settings(&self) -> Settings {
        let extensions = self.inner.extensions();
        let loaded = self.inner.store.load_prefs(extensions.global_additions());
        let defaults = self.inner.default_options();
        Settings {
            // The default model's provider can be used.
            has_api_key: self.inner.providers().usable(&defaults.model),
            defaults,
            // Choosing a default mode is the one decision onboarding asks for.
            onboarded: loaded.explicit.iter().any(|key| key == keys::DEFAULT_MODE),
        }
    }

    pub fn set_defaults(&self, options: AgentOptions) -> Result<()> {
        // An effort left as shown keeps following the model's own default
        // (or the effort the user chose before); only a change is saved.
        let effort_changed = options.effort != self.inner.default_options().effort;
        let mut entries = vec![
            (keys::DEFAULT_MODEL, Value::String(options.model)),
            (keys::DEFAULT_MODE, serde_json::to_value(options.mode)?),
        ];
        if effort_changed {
            entries.push((keys::DEFAULT_EFFORT, serde_json::to_value(options.effort)?));
        }
        let extensions = self.inner.extensions();
        let mut text = self.inner.store.settings_text();
        for (key, value) in entries {
            text =
                preferences::with_setting(&text, key, Some(value), extensions.global_additions())
                    .map_err(|e| anyhow!(e))?;
        }
        self.inner.store.save_settings_text(&text)
    }

    /// One on/off setting's effective value, read fresh from settings.json.
    pub fn preference_on(&self, key: &str) -> bool {
        self.inner.prefs().bool(key)
    }

    pub fn preferences(&self) -> Preferences {
        let text = self.inner.store.settings_text();
        let extensions = self.inner.extensions();
        let additions = extensions.global_additions();
        let loaded = preferences::load_managed(&text, additions, self.inner.store.managed());
        Preferences {
            path: self
                .inner
                .store
                .settings_path()
                .to_string_lossy()
                .into_owned(),
            values: loaded.prefs.values().clone(),
            specs: self.with_user_profiles(
                self.with_model_suggestions(preferences::specs(additions)),
                &loaded.prefs,
            ),
            // An unreadable config.json shows here, since it stops keys from saving.
            problems: loaded
                .problems
                .into_iter()
                .chain(self.inner.store.config_problem())
                .collect(),
            locked: loaded.locked,
            text,
        }
    }

    /// The model settings offer the models providers list now.
    fn with_model_suggestions(
        &self,
        mut specs: Vec<crate::protocol::SettingSpec>,
    ) -> Vec<crate::protocol::SettingSpec> {
        let models: Vec<EnumOption> = self
            .models()
            .into_iter()
            .map(|m| EnumOption {
                label: format!("{} ({})", m.label, m.provider),
                description: m.note,
                value: m.id,
            })
            .collect();
        for spec in specs
            .iter_mut()
            .filter(|s| s.key == keys::DEFAULT_MODEL || s.key == keys::TITLE_MODEL)
        {
            if let SettingKind::Enum { options, .. } = &mut spec.kind {
                options.extend(models.iter().cloned());
            }
        }
        specs
    }

    /// `agent.modelProfile` also offers the user's own profiles.
    fn with_user_profiles(
        &self,
        mut specs: Vec<crate::protocol::SettingSpec>,
        prefs: &Prefs,
    ) -> Vec<crate::protocol::SettingSpec> {
        let own: Vec<ModelProfile> = prefs.get(keys::MODEL_PROFILES).unwrap_or_default();
        let spec = specs.iter_mut().find(|s| s.key == keys::MODEL_PROFILE);
        if let Some(SettingKind::Enum { options, .. }) = spec.map(|s| &mut s.kind) {
            options.extend(own.into_iter().map(|p| EnumOption {
                value: format!("{}{}", preferences::USER_PROFILE_PREFIX, p.id),
                label: p.title,
                description: p.description,
            }));
        }
        specs
    }

    /// Set one setting, or remove it (back to its default) with `None`.
    pub fn set_preference(&self, key: &str, value: Option<Value>) -> Result<Preferences> {
        if self.inner.store.managed().is_locked(key) {
            bail!("\"{key}\" is set by your organization");
        }
        let extensions = self.inner.extensions();
        let additions = extensions.global_additions();
        let text =
            preferences::with_setting(&self.inner.store.settings_text(), key, value, additions)
                .map_err(|e| anyhow!(e))?;
        let providers_before = super::extensions::provider_files(&extensions);
        let commands_before = self.inner.key_command_settings();
        self.inner.store.save_settings_text(&text)?;
        // Extension providers may use the value through `${setting:}`.
        if super::extensions::provider_files(&extensions) != providers_before
            || self.inner.key_command_settings() != commands_before
        {
            self.inner.reload_providers();
        }
        Ok(self.preferences())
    }

    /// Replace settings.json, keeping the user's formatting. Entries that don't
    /// fit their setting are kept in the file and reported as problems.
    pub fn write_preferences_file(&self, text: &str) -> Result<Preferences> {
        preferences::parse_object(text).map_err(|e| anyhow!(e))?;
        let commands_before = self.inner.key_command_settings();
        self.inner.store.save_settings_text(text)?;
        if self.inner.key_command_settings() != commands_before {
            self.inner.reload_providers();
        }
        Ok(self.preferences())
    }
}

/// The default options as the settings have them. Without a chosen effort,
/// the effort is `high` until the model's own replaces it
/// (`Inner::default_options`).
pub(super) fn defaults(prefs: &Prefs) -> AgentOptions {
    AgentOptions {
        model: prefs.str(keys::DEFAULT_MODEL).to_owned(),
        effort: chosen_effort(prefs).unwrap_or(Effort::High),
        mode: prefs
            .get(keys::DEFAULT_MODE)
            .unwrap_or(PermissionMode::FullAuto),
    }
}

/// The default effort the user chose, if they chose one rather than each
/// model's own.
pub(super) fn chosen_effort(prefs: &Prefs) -> Option<Effort> {
    prefs.get(keys::DEFAULT_EFFORT)
}

/// A model's own default effort: what its provider says, else `high`, what
/// most models default to.
pub(super) fn model_effort(model: Option<&crate::provider::ModelDef>) -> Effort {
    model.and_then(|m| m.default_effort).unwrap_or(Effort::High)
}
