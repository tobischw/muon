//! Every provider Muon knows, with its key and models, and routing of
//! requests by model id.
//!
//! Definitions come from extensions (the bundled `muon.providers` holds the
//! built-in ones); users add or override providers with files in
//! `~/.muon/providers/`. A provider's key comes from a command when one is
//! set for it (`key_command`), else from a saved key, the environment or AWS.
//! A file that doesn't parse is reported and skipped, never fatal. Model lists come from
//! each provider's API, falling back to the last list fetched, then to the
//! file's `models`. A registry is an immutable snapshot; changes build a new one.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::aws::{self, CredentialSource};
use super::definition::{self, DEFAULT_PROVIDER, ModelDef, ModelList, ProviderDef, Tier};
use super::http::Credential;
use super::key_command::KeyCommand;
use super::profile;
use super::{ListedModel, Provider, ProviderError, connect};
use crate::protocol::{
    KeyStatus, ModelInfo, ModelPricing, ProviderApi, ProviderSummary, ProviderTierModels, TierModel,
};

#[derive(Clone)]
pub struct Registry {
    entries: Vec<Entry>,
}

#[derive(Clone)]
struct Entry {
    id: String,
    /// From a bundled extension, so it can't be removed.
    built_in: bool,
    /// The extension whose definition this is (or that a user file overrides).
    extension_id: Option<String>,
    /// The user's file, for user providers and overrides.
    path: Option<PathBuf>,
    error: Option<String>,
    /// `None` when the file is broken (and isn't an override of a built-in).
    def: Option<Arc<ProviderDef>>,
    key: Option<String>,
    /// Prints the key; used instead of `key`.
    command: Option<Arc<KeyCommand>>,
    key_status: KeyStatus,
    /// The environment variable the credentials come from, if they do.
    key_env: Option<String>,
    /// For providers on AWS; kept across model list updates so resolved
    /// credentials stay cached.
    aws: Option<Arc<aws::Session>>,
    models: Arc<Vec<ModelDef>>,
    provider: Option<Arc<dyn Provider>>,
}

/// One provider definition file an extension contributes, in the format of
/// docs/providers.md.
#[derive(Debug, Clone)]
pub struct ContributedProvider {
    pub extension_id: String,
    /// From a bundled extension: listed as built in, and never removable.
    pub bundled: bool,
    /// For problems that name the file.
    pub path: PathBuf,
    /// The file's text with variables substituted.
    pub json: String,
}

/// Where a registry's providers, keys and cached model lists come from.
pub struct Sources<'a> {
    /// Definitions from active extensions, by extension id.
    pub contributed: &'a [ContributedProvider],
    pub user_dir: &'a Path,
    pub keys: &'a BTreeMap<String, String>,
    /// Commands that print keys, by key slot like `keys`. Only ever from the
    /// user's own settings or the organization's managed settings.
    pub commands: &'a BTreeMap<String, Arc<KeyCommand>>,
    /// The last model list fetched for a provider.
    pub cached_models: &'a dyn Fn(&str) -> Option<Vec<ListedModel>>,
}

impl Registry {
    pub fn load(sources: &Sources) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        // Built-in providers first, so no other extension can take their ids.
        let (bundled, others): (Vec<_>, Vec<_>) =
            sources.contributed.iter().partition(|file| file.bundled);
        for file in bundled.into_iter().chain(others) {
            let origin = Some(file.extension_id.clone());
            let entry = match definition::parse(&file.json) {
                // The first extension (built in, then by id) to define a provider keeps it.
                Ok(def) if entries.iter().any(|e| e.id == def.id) => Entry::broken(
                    format!("{} ({})", def.id, file.extension_id),
                    file.path.clone(),
                    format!("Another extension already provides \"{}\"", def.id),
                ),
                Ok(def) => Entry::new(def, file.bundled, None),
                Err(error) => Entry::broken(
                    format!("{} ({})", file.path.display(), file.extension_id),
                    file.path.clone(),
                    format!("{}: {error}", file.path.display()),
                ),
            };
            // `path` is only ever the user's own file, which "remove" deletes.
            entries.push(Entry {
                extension_id: origin,
                path: None,
                ..entry
            });
        }
        // A missing user folder just means no user providers.
        let user_files = definition::load_dir(sources.user_dir).unwrap_or_default();
        let mut user_ids = HashSet::new();
        for (path, parsed) in user_files {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let id = parsed.as_ref().map_or(stem, |def| def.id.clone());
            let existing = entries.iter().position(|e| e.id == id);
            if !user_ids.insert(id.clone()) {
                let error = format!("Another file already defines the provider \"{id}\"");
                entries.push(Entry::broken(
                    format!("{id} ({})", path.display()),
                    path,
                    error,
                ));
                continue;
            }
            match (parsed, existing) {
                (Ok(def), Some(index)) => {
                    let extension_id = entries[index].extension_id.take();
                    let built_in = entries[index].built_in;
                    entries[index] = Entry {
                        extension_id,
                        ..Entry::new(def, built_in, Some(path))
                    };
                }
                (Ok(def), None) => entries.push(Entry::new(def, false, Some(path))),
                // A broken override leaves the extension's definition in use, with the error shown.
                (Err(error), Some(index)) => {
                    entries[index].error = Some(format!("{error} (using the built-in definition)"));
                    entries[index].path = Some(path);
                }
                (Err(error), None) => entries.push(Entry::broken(id, path, error)),
            }
        }
        for entry in &mut entries {
            entry.connect(sources, (sources.cached_models)(&entry.id));
        }
        Self { entries }
    }

    /// This registry with a freshly fetched model list for one provider.
    pub fn with_models(&self, id: &str, listed: Vec<ListedModel>) -> Self {
        let mut next = self.clone();
        if let Some(entry) = next.entries.iter_mut().find(|e| e.id == id) {
            entry.set_models(Some(listed));
        }
        next
    }

    /// Route every model of provider `id` to `provider`: how an embedder plugs in a model API of
    /// its own, or a test a scripted model.
    pub fn with_provider(&self, id: &str, provider: Arc<dyn Provider>) -> Self {
        let mut next = self.clone();
        if let Some(entry) = next.entries.iter_mut().find(|e| e.id == id) {
            entry.provider = Some(provider);
        }
        next
    }

    pub fn summaries(&self) -> Vec<ProviderSummary> {
        self.entries.iter().map(Entry::summary).collect()
    }

    /// Where provider `id`'s key is saved in `config.json`'s `apiKeys`.
    pub fn key_slot(&self, id: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(Entry::key_slot)
    }

    /// The variables provider files read keys from (`auth.env`).
    pub fn key_vars(&self) -> impl Iterator<Item = String> + '_ {
        self.entries
            .iter()
            .filter_map(|e| e.def.as_ref()?.auth.as_ref()?.env.clone())
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        self.entries.iter().flat_map(Entry::model_infos).collect()
    }

    /// The provider for a model id, and the id the provider knows it by.
    pub fn route(&self, model: &str) -> Result<(Arc<dyn Provider>, String), ProviderError> {
        let (entry, local) = self.resolve(model).ok_or_else(|| {
            ProviderError::Api(format!("No provider offers the model \"{model}\""))
        })?;
        let provider = entry.provider.clone().ok_or_else(|| {
            let why = entry.error.as_deref().unwrap_or("it isn't set up");
            ProviderError::Api(format!(
                "The provider \"{}\" can't be used: {why}",
                entry.id
            ))
        })?;
        Ok((provider, local.to_owned()))
    }

    /// The model's qualified id, if its provider lists it.
    pub fn qualify(&self, model: &str) -> Option<String> {
        let (entry, local) = self.resolve(model)?;
        entry
            .models
            .iter()
            .any(|m| m.id == local)
            .then(|| format!("{}:{local}", entry.id))
    }

    /// The model of `tier` from the same provider as `model`, qualified:
    /// the newest match of the tier's first glob that has one.
    /// Model ids with a vendor in front (OpenRouter's `vendor/model`) stay
    /// with `model`'s vendor. `None` when the provider lists none.
    pub fn tier_model(&self, model: &str, tier: Tier) -> Option<String> {
        let (entry, local) = self.resolve(model)?;
        entry
            .tier_match(tier, |id| vendor(id) == vendor(local))
            .map(|id| format!("{}:{id}", entry.id))
    }

    /// What an entry of a model profile (`provider:glob`) names now: the
    /// newest listed match, qualified, when its provider can be used.
    pub fn profile_pick(&self, entry: &str) -> ProfilePick {
        let Some((provider, glob)) = profile::split_entry(entry) else {
            return ProfilePick::Nothing;
        };
        let Some(found) = self.entries.iter().find(|e| e.id == provider) else {
            return ProfilePick::Nothing;
        };
        if !found.usable() {
            return ProfilePick::NeedsKey(found.id.clone());
        }
        found
            .newest(|id| definition::matches(glob, id).then_some(0))
            .map_or(ProfilePick::Nothing, |id| {
                ProfilePick::Model(format!("{}:{id}", found.id))
            })
    }

    /// The tier `model` belongs to, from its provider's `tiers`.
    pub fn model_tier(&self, model: &str) -> Option<Tier> {
        let (entry, local) = self.resolve(model)?;
        entry.def.as_ref()?.tier_of(local)
    }

    /// What's known about `model`: its provider's listing and hints, as
    /// requests use them. `None` when no provider serves it.
    pub fn model_def(&self, model: &str) -> Option<ModelDef> {
        let (entry, local) = self.resolve(model)?;
        if let Some(listed) = entry.models.iter().find(|m| m.id == local) {
            return Some(listed.clone());
        }
        Some(entry.def.as_ref()?.describe(&ListedModel {
            id: local.to_owned(),
            ..ListedModel::default()
        }))
    }

    /// What `model` costs, when its provider lists it with prices.
    pub fn pricing(&self, model: &str) -> Option<ModelPricing> {
        let (entry, local) = self.resolve(model)?;
        entry.models.iter().find(|m| m.id == local)?.pricing.clone()
    }

    /// A cheap model from the same provider as `model`, for small side calls
    /// (naming threads), qualified: its fast tier (the same vendor's first,
    /// then any), else a model noted "Cheapest", then "Fast". `None` when the
    /// provider lists none of those.
    pub fn title_model(&self, model: &str) -> Option<String> {
        if let Some(fast) = self.tier_model(model, Tier::Fast) {
            return Some(fast);
        }
        let (entry, _) = self.resolve(model)?;
        let by_note = || {
            ["Cheapest", "Fast"].iter().find_map(|note| {
                let m = entry.models.iter().find(|m| m.note == *note)?;
                Some(m.id.as_str())
            })
        };
        let chosen = entry.tier_match(Tier::Fast, |_| true).or_else(by_note)?;
        Some(format!("{}:{chosen}", entry.id))
    }

    /// Whether a model's provider has a key, or needs none.
    pub fn usable(&self, model: &str) -> bool {
        self.resolve(model).is_some_and(|(entry, _)| entry.usable())
    }

    /// The first usable provider's preferred model, qualified.
    pub fn default_model(&self) -> Option<String> {
        self.entries
            .iter()
            .filter(|e| e.usable())
            .find_map(|e| Some(format!("{}:{}", e.id, e.models.first()?.id)))
    }

    /// Providers whose model list can be fetched now: all, or just `only`.
    pub fn listable(&self, only: Option<&str>) -> Vec<(String, Arc<dyn Provider>)> {
        self.entries
            .iter()
            .filter(|e| only.is_none_or(|id| e.id == id))
            .filter(|e| e.usable())
            .filter(|e| {
                e.def
                    .as_ref()
                    .is_some_and(|d| d.model_list() != ModelList::None)
            })
            .filter_map(|e| Some((e.id.clone(), e.provider.clone()?)))
            .collect()
    }

    /// Providers whose credit can be asked for now: all, or just `only`.
    pub fn with_balance(&self, only: Option<&str>) -> Vec<(String, Arc<dyn Provider>)> {
        self.entries
            .iter()
            .filter(|e| only.is_none_or(|id| e.id == id))
            .filter(|e| e.usable())
            .filter(|e| e.def.as_ref().is_some_and(|d| d.balance.is_some()))
            .filter_map(|e| Some((e.id.clone(), e.provider.clone()?)))
            .collect()
    }

    /// The id of the provider that serves `model`.
    pub fn provider_id(&self, model: &str) -> Option<String> {
        self.resolve(model).map(|(entry, _)| entry.id.clone())
    }

    /// The user's file for a provider, and the extension whose definition
    /// stands behind it, if one does.
    pub fn file(&self, id: &str) -> Option<(Option<&Path>, Option<&str>)> {
        let entry = self.entries.iter().find(|e| e.id == id)?;
        Some((entry.path.as_deref(), entry.extension_id.as_deref()))
    }

    pub fn summary(&self, id: &str) -> Option<ProviderSummary> {
        self.entries.iter().find(|e| e.id == id).map(Entry::summary)
    }

    /// `provider:model` addresses a provider directly (split at the first
    /// colon, so `ollama:llama3:8b` works). A bare id, as stored before
    /// providers existed, belongs to the provider that lists it, else to
    /// Anthropic.
    fn resolve<'m>(&self, model: &'m str) -> Option<(&Entry, &'m str)> {
        if let Some((provider, local)) = model.split_once(':')
            && let Some(entry) = self.entries.iter().find(|e| e.id == provider)
        {
            return Some((entry, local));
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.models.iter().any(|m| m.id == model))
            .or_else(|| self.entries.iter().find(|e| e.id == DEFAULT_PROVIDER))?;
        Some((entry, model))
    }
}

/// What a model profile's entry resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfilePick {
    /// A listed model, qualified.
    Model(String),
    /// The provider exists but has no key.
    NeedsKey(String),
    /// No such provider, or none of its listed models match.
    Nothing,
}

/// The vendor part of a model id such as OpenRouter's `vendor/model`;
/// empty for ids without one.
fn vendor(id: &str) -> &str {
    id.rsplit_once('/').map_or("", |(vendor, _)| vendor)
}

/// The numbers in a model id, to compare versions: `gemini-3.5-flash-lite` is `[3, 5]`.
fn version(id: &str) -> Vec<u64> {
    id.split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

impl Entry {
    fn new(def: ProviderDef, built_in: bool, path: Option<PathBuf>) -> Self {
        Self {
            id: def.id.clone(),
            built_in,
            extension_id: None,
            path,
            error: None,
            def: Some(Arc::new(def)),
            key: None,
            command: None,
            key_status: KeyStatus::Missing,
            key_env: None,
            aws: None,
            models: Arc::default(),
            provider: None,
        }
    }

    fn broken(id: String, path: PathBuf, error: String) -> Self {
        Self {
            id,
            built_in: false,
            extension_id: None,
            path: Some(path),
            error: Some(error),
            def: None,
            key: None,
            command: None,
            key_status: KeyStatus::Missing,
            key_env: None,
            aws: None,
            models: Arc::default(),
            provider: None,
        }
    }

    /// Settle the credentials (a command, a saved key, then the
    /// environment's, then for AWS providers the AWS credential chain) and
    /// build the provider.
    fn connect(&mut self, sources: &Sources, cached: Option<Vec<ListedModel>>) {
        let keys = sources.keys;
        let Some(def) = &self.def else { return };
        let auth = def.auth.as_ref();
        self.aws = auth.and_then(|a| a.aws.as_ref()).map(|aws| {
            Arc::new(aws::Session::new(
                aws.service.clone(),
                aws.profile.clone(),
                def.region.clone(),
            ))
        });
        self.key_env = auth.and_then(|a| a.env.clone());
        let saved = keys.get(&self.key_slot()).filter(|k| !k.trim().is_empty());
        let from_env = || {
            let name = auth?.env.as_deref()?;
            std::env::var(name).ok().filter(|k| !k.trim().is_empty())
        };
        (self.key, self.key_status) = match (auth, saved) {
            (None, _) => (None, KeyStatus::NotNeeded),
            (Some(_), Some(key)) => (Some(key.clone()), KeyStatus::Saved),
            (Some(_), None) => match from_env() {
                Some(key) => (Some(key), KeyStatus::Env),
                None => (None, KeyStatus::Missing),
            },
        };
        let aws_source = self.aws.as_ref().and_then(|aws| aws.credential_source());
        if let (KeyStatus::Missing, Some(source)) = (self.key_status, aws_source) {
            self.key_status = KeyStatus::Env;
            self.key_env = match source {
                CredentialSource::EnvVar(name) => Some(name.to_owned()),
                CredentialSource::ConfigFiles => None,
            };
        }
        // A command wins over every other key, as Claude Code's helper does.
        self.command = auth.and(sources.commands.get(&self.key_slot()).cloned());
        if self.command.is_some() {
            self.key_status = KeyStatus::Command;
        }
        self.set_models(cached);
    }

    /// Use `listed` (or the file's `models` without a list) as the model
    /// table: described with the file's hints, preferred models first, then
    /// newest first.
    fn set_models(&mut self, listed: Option<Vec<ListedModel>>) {
        let Some(def) = self.def.clone() else { return };
        let listed = match (listed, def.model_list()) {
            (Some(listed), list) if list != ModelList::None => listed,
            _ => def
                .models
                .iter()
                .map(|id| ListedModel {
                    id: id.clone(),
                    ..ListedModel::default()
                })
                .collect(),
        };
        let mut models: Vec<ModelDef> = listed.iter().map(|m| def.describe(m)).collect();
        // Stable, so the list's own order breaks ties.
        models.sort_by_key(|m| {
            let preference = def.preference(&m.id).unwrap_or(usize::MAX);
            (preference, Reverse(m.created))
        });
        self.models = Arc::new(models);
        let credential = match (&self.command, &self.key) {
            (Some(command), _) => Credential::Command(command.clone()),
            (None, Some(key)) => Credential::Key(key.clone()),
            (None, None) => Credential::None,
        };
        self.provider = Some(connect(
            def,
            credential,
            self.aws.clone(),
            self.models.clone(),
        ));
    }

    /// The newest model among those `keep` accepts that matches the tier's
    /// best glob with a match. Lists without dates (Gemini's) put old models
    /// first, so the version in the id breaks ties; then the list's order.
    fn tier_match(&self, tier: Tier, keep: impl Fn(&str) -> bool) -> Option<&str> {
        let def = self.def.as_ref()?;
        self.newest(|id| keep(id).then(|| def.tier_preference(tier, id)).flatten())
    }

    /// The newest model among those `rank` ranks, best (lowest) rank first.
    fn newest(&self, rank: impl Fn(&str) -> Option<usize>) -> Option<&str> {
        self.models
            .iter()
            .filter_map(|m| Some((rank(&m.id)?, m)))
            .min_by_key(|(rank, m)| (*rank, Reverse(m.created), Reverse(version(&m.id))))
            .map(|(_, m)| m.id.as_str())
    }

    fn usable(&self) -> bool {
        self.def.is_some() && self.key_status != KeyStatus::Missing
    }

    /// The provider id for a built-in provider (keys saved before slots
    /// existed are theirs) and for the user's own files; for another
    /// extension's provider, `<extension id>/<provider id>`. A key is only
    /// ever sent to the provider it was entered for.
    fn key_slot(&self) -> String {
        match (&self.extension_id, self.built_in) {
            (Some(extension), false) => format!("{extension}/{}", self.id),
            _ => self.id.clone(),
        }
    }

    fn summary(&self) -> ProviderSummary {
        let def = self.def.as_deref();
        ProviderSummary {
            id: self.id.clone(),
            name: def.map_or_else(|| self.id.clone(), |d| d.name.clone()),
            api: def.map_or(ProviderApi::OpenaiChat, |d| d.api),
            built_in: self.built_in,
            path: self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            key_status: self.key_status,
            key_env: self.key_env.clone(),
            key_command: self.command.as_ref().map(|c| c.info().clone()),
            error: self.error.clone(),
            models: self.model_infos(),
            extension_id: self.extension_id.clone(),
            local: def.is_some_and(|d| super::definition::is_local_base_url(&d.base_url)),
            tiers: self.tier_models(),
        }
    }

    /// Each tier's globs that match a listed model, with the newest match.
    fn tier_models(&self) -> ProviderTierModels {
        let Some(def) = self.def.as_deref() else {
            return ProviderTierModels::default();
        };
        let families = |tier| -> Vec<TierModel> {
            def.tier_globs(tier)
                .iter()
                .filter_map(|glob| {
                    let id = self.newest(|id| definition::matches(glob, id).then_some(0))?;
                    Some(TierModel {
                        entry: format!("{}:{glob}", self.id),
                        model: format!("{}:{id}", self.id),
                    })
                })
                .collect()
        };
        ProviderTierModels {
            frontier: families(Tier::Frontier),
            standard: families(Tier::Standard),
            fast: families(Tier::Fast),
        }
    }

    fn model_infos(&self) -> Vec<ModelInfo> {
        let Some(def) = &self.def else {
            return Vec::new();
        };
        self.models
            .iter()
            .map(|m| ModelInfo {
                id: format!("{}:{}", self.id, m.id),
                label: m.label().to_owned(),
                provider: def.name.clone(),
                provider_id: self.id.clone(),
                note: m.note.clone(),
                available: self.usable(),
                context_window: m.context_window,
                pricing: m.pricing.clone(),
            })
            .collect()
    }
}

/// Registries built from the bundled provider files, for tests.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::*;

    /// A registry with the built-in providers, `user_files` in the user's
    /// folder, saved `keys`, and `cached` model lists.
    pub fn registry(
        user_files: &[(&str, &str)],
        keys: &[(&str, &str)],
        cached: &[(&str, &[&str])],
    ) -> Registry {
        let user_dir = tempfile::tempdir().unwrap();
        for (name, text) in user_files {
            std::fs::write(user_dir.path().join(name), text).unwrap();
        }
        let keys: BTreeMap<String, String> = keys
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let cached = |id: &str| {
            let (_, ids) = cached.iter().find(|(p, _)| *p == id)?;
            Some(
                ids.iter()
                    .map(|id| ListedModel {
                        id: id.to_string(),
                        ..ListedModel::default()
                    })
                    .collect(),
            )
        };
        Registry::load(&Sources {
            contributed: &bundled_providers(),
            user_dir: user_dir.path(),
            keys: &keys,
            commands: &BTreeMap::new(),
            cached_models: &cached,
        })
    }

    /// The `muon.providers` definitions, as the extension registry hands them over.
    fn bundled_providers() -> Vec<ContributedProvider> {
        definition::load_dir(&definition::repo_builtins_dir())
            .unwrap()
            .into_iter()
            .map(|(path, _)| ContributedProvider {
                extension_id: "muon.providers".into(),
                bundled: true,
                json: std::fs::read_to_string(&path).unwrap(),
                path,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::registry;
    use super::*;

    fn ids(registry: &Registry) -> Vec<String> {
        registry.models().into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn models_come_from_the_cached_list_with_hints_and_preferred_order() {
        let registry = registry(
            &[],
            &[("anthropic", "k")],
            &[(
                "anthropic",
                &["claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5"],
            )],
        );
        assert_eq!(
            ids(&registry),
            [
                "anthropic:claude-opus-5-5",
                "anthropic:claude-sonnet-5-5",
                "anthropic:claude-haiku-5-5"
            ]
        );
        let opus = &registry.models()[0];
        assert_eq!(
            (opus.note.as_str(), opus.provider.as_str()),
            ("Best", "Anthropic")
        );
        assert!(opus.available);
        assert_eq!(opus.pricing.as_ref().unwrap().input, Some(4.0));
        assert_eq!(
            registry.default_model().as_deref(),
            Some("anthropic:claude-opus-5-5")
        );
    }

    #[test]
    fn title_models_are_cheap_models_of_the_same_provider() {
        let registry = registry(
            &[(
                "local.json",
                r#"{"id":"local","name":"Local","api":"openai-chat","baseUrl":"http://localhost:1/v1",
                    "auth":null,"modelList":"none","models":["big","small"],
                    "modelHints":[{"match":"small","note":"Fast"}]}"#,
            )],
            &[("anthropic", "k"), ("openai", "k")],
            &[
                (
                    "anthropic",
                    &["claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5"],
                ),
                ("openai", &["gpt-6.2-sol"]),
            ],
        );
        // The file's fast tier.
        assert_eq!(
            registry.title_model("anthropic:claude-opus-5-5").as_deref(),
            Some("anthropic:claude-haiku-5-5")
        );
        // A bare id resolves to its provider first.
        assert_eq!(
            registry.title_model("claude-opus-5-5").as_deref(),
            Some("anthropic:claude-haiku-5-5")
        );
        // No glob: the model noted "Fast".
        assert_eq!(
            registry.title_model("local:big").as_deref(),
            Some("local:small")
        );
        // Nothing cheap listed: the caller falls back to the thread's model.
        assert_eq!(registry.title_model("openai:gpt-6.2-sol"), None);
    }

    #[test]
    fn lists_without_dates_resolve_tiers_to_the_newest_version() {
        // Gemini lists its models oldest first and without dates. Google
        // retires old models, so the oldest flash-lite can fail every call.
        let registry = registry(
            &[],
            &[("gemini", "k")],
            &[(
                "gemini",
                &[
                    "gemini-flash-lite-latest",
                    "gemini-2.5-flash-lite",
                    "gemini-3.5-flash-lite",
                    "gemini-3.1-flash-lite",
                    "gemini-4-neon",
                ],
            )],
        );
        assert_eq!(
            registry.title_model("gemini:gemini-4-neon").as_deref(),
            Some("gemini:gemini-3.5-flash-lite")
        );
        assert_eq!(version("gemini-3.5-flash-lite"), [3, 5]);
        assert_eq!(version("claude-haiku-4-5-20251001"), [4, 5, 20251001]);
    }

    #[test]
    fn tiers_resolve_to_the_newest_listed_match_of_each_provider() {
        let registry = registry(
            &[],
            &[
                ("anthropic", "k"),
                ("openai", "k"),
                ("gemini", "k"),
                ("bedrock", "k"),
                ("openrouter", "k"),
            ],
            &[
                (
                    "anthropic",
                    &["claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5"],
                ),
                (
                    "openai",
                    &[
                        "gpt-6.2-astra",
                        "gpt-6.2-sol",
                        "gpt-6.1-terra",
                        "gpt-6-luna",
                    ],
                ),
                (
                    "gemini",
                    &[
                        "gemini-4-carbon",
                        "gemini-4-neon",
                        "gemini-4-hydrogen",
                        "gemini-3.5-flash-lite",
                    ],
                ),
                (
                    "bedrock",
                    &[
                        "us.anthropic.claude-opus-5-5",
                        "us.anthropic.claude-sonnet-5-5",
                        "us.anthropic.claude-haiku-5-5",
                        "us.meta.llama4",
                    ],
                ),
                (
                    "openrouter",
                    &[
                        "anthropic/claude-opus-5-5",
                        "anthropic/claude-haiku-5-5",
                        "openai/gpt-6.2-sol",
                        "openai/gpt-6-luna",
                        "qwen/qwen3-coder",
                    ],
                ),
            ],
        );
        let tier = |model: &str, tier: Tier| registry.tier_model(model, tier);
        let cases = [
            (
                "anthropic:claude-opus-5-5",
                Tier::Fast,
                "anthropic:claude-haiku-5-5",
            ),
            (
                "anthropic:claude-opus-5-5",
                Tier::Standard,
                "anthropic:claude-sonnet-5-5",
            ),
            ("openai:gpt-6.2-astra", Tier::Fast, "openai:gpt-6-luna"),
            ("openai:gpt-6.2-astra", Tier::Standard, "openai:gpt-6.2-sol"),
            (
                "gemini:gemini-4-carbon",
                Tier::Fast,
                "gemini:gemini-3.5-flash-lite",
            ),
            (
                "gemini:gemini-4-carbon",
                Tier::Standard,
                "gemini:gemini-4-neon",
            ),
            (
                "bedrock:us.anthropic.claude-opus-5-5",
                Tier::Fast,
                "bedrock:us.anthropic.claude-haiku-5-5",
            ),
            // OpenRouter stays with the model's vendor.
            (
                "openrouter:anthropic/claude-opus-5-5",
                Tier::Fast,
                "openrouter:anthropic/claude-haiku-5-5",
            ),
            (
                "openrouter:openai/gpt-6.2-sol",
                Tier::Fast,
                "openrouter:openai/gpt-6-luna",
            ),
        ];
        for (model, wanted, expected) in cases {
            assert_eq!(
                tier(model, wanted).as_deref(),
                Some(expected),
                "{model} {wanted:?}"
            );
        }
        assert_eq!(
            tier("openrouter:anthropic/claude-opus-5-5", Tier::Standard),
            None
        );
        assert_eq!(tier("openrouter:qwen/qwen3-coder", Tier::Fast), None);

        let of = |model: &str| registry.model_tier(model);
        assert_eq!(of("anthropic:claude-opus-5-5"), Some(Tier::Frontier));
        assert_eq!(of("anthropic:claude-fable-5-2"), Some(Tier::Frontier));
        assert_eq!(of("claude-sonnet-5-5"), Some(Tier::Standard));
        assert_eq!(of("openai:gpt-6.1-terra"), Some(Tier::Fast));
        assert_eq!(of("bedrock:us.meta.llama4"), None);
        assert_eq!(of("test"), None);
        assert_eq!(
            registry
                .pricing("anthropic:claude-haiku-5-5")
                .and_then(|p| p.input),
            Some(0.1)
        );

        // Summaries name each tier's families with a listed model, best first.
        let families = |id: &str, tier: fn(&ProviderTierModels) -> &Vec<TierModel>| {
            let summary = registry.summary(id).unwrap();
            tier(&summary.tiers)
                .iter()
                .map(|f| (f.entry.clone(), f.model.clone()))
                .collect::<Vec<_>>()
        };
        let pair = |entry: &str, model: &str| (entry.to_owned(), model.to_owned());
        assert_eq!(
            families("anthropic", |t| &t.frontier),
            [pair("anthropic:claude-opus-*", "anthropic:claude-opus-5-5")]
        );
        assert_eq!(
            families("openai", |t| &t.fast),
            [
                pair("openai:gpt-*-luna", "openai:gpt-6-luna"),
                pair("openai:gpt-*-terra", "openai:gpt-6.1-terra"),
            ]
        );
        assert_eq!(
            families("openrouter", |t| &t.fast),
            [
                pair(
                    "openrouter:anthropic/claude-haiku-*",
                    "openrouter:anthropic/claude-haiku-5-5"
                ),
                pair(
                    "openrouter:openai/gpt-*-luna",
                    "openrouter:openai/gpt-6-luna"
                ),
            ]
        );
    }

    #[test]
    fn providers_without_a_list_or_cache_offer_no_models() {
        let registry = registry(&[], &[], &[]);
        assert!(registry.models().is_empty());
        assert_eq!(registry.default_model(), None);
        let summaries = registry.summaries();
        let names: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            names,
            [
                "anthropic",
                "bedrock",
                "gemini",
                "inception",
                "openai",
                "openrouter"
            ]
        );
    }

    #[test]
    fn inception_offers_mercury_3_first_as_its_fast_model() {
        use crate::protocol::Effort;

        let registry = registry(
            &[],
            &[("inception", "k")],
            &[("inception", &["mercury-2", "mercury-2.5", "mercury-3"])],
        );
        let models = registry.models();
        let shown: Vec<(&str, &str)> = models
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("inception:mercury-3", "Mercury 3"),
                ("inception:mercury-2.5", "Mercury 2.5"),
                ("inception:mercury-2", "Mercury 2"),
            ]
        );
        assert_eq!(
            registry.default_model().as_deref(),
            Some("inception:mercury-3")
        );
        // Mercury is quick and cheap: fast only, so a profile can give it quick work under any model.
        assert_eq!(
            registry
                .tier_model("inception:mercury-2", Tier::Fast)
                .as_deref(),
            Some("inception:mercury-3")
        );
        assert_eq!(registry.model_tier("inception:mercury-3"), Some(Tier::Fast));
        let (entry, _) = registry.resolve("inception:mercury-3").unwrap();
        let mercury = &entry.models[0];
        assert!(mercury.reasoning);
        assert_eq!(
            mercury.efforts.as_deref(),
            Some([Effort::Low, Effort::Medium, Effort::High].as_slice())
        );
    }

    #[test]
    fn resolves_qualified_and_bare_ids() {
        let registry = registry(
            &[(
                "ollama.json",
                r#"{"id":"ollama","name":"Ollama","api":"openai-chat","baseUrl":"http://localhost:11434/v1",
                    "modelList":"none","models":["llama3:8b"]}"#,
            )],
            &[],
            &[("openai", &["gpt-6.2-sol"])],
        );
        let route = |model: &str| registry.route(model).map(|(_, local)| local).unwrap();
        assert_eq!(route("ollama:llama3:8b"), "llama3:8b");
        assert_eq!(route("anthropic:claude-opus-5-5"), "claude-opus-5-5");
        // Bare ids from before providers: whoever lists them, else Anthropic.
        assert_eq!(route("gpt-6.2-sol"), "gpt-6.2-sol");
        assert_eq!(
            registry.qualify("gpt-6.2-sol").as_deref(),
            Some("openai:gpt-6.2-sol")
        );
        assert_eq!(
            registry.qualify("openai:gpt-6.2-sol").as_deref(),
            Some("openai:gpt-6.2-sol")
        );
        assert_eq!(route("claude-opus-5-5"), "claude-opus-5-5");
        assert!(registry.usable("ollama:llama3:8b"), "Ollama needs no key");
        if std::env::var("ANTHROPIC_API_KEY").is_err() {
            assert!(!registry.usable("claude-opus-5-5"));
        }
        assert_eq!(registry.qualify("claude-opus-5-5"), None, "not listed yet");
        // Unknown provider prefixes are part of a bare id.
        assert_eq!(route("nope:x"), "nope:x");
        assert_eq!(
            registry.default_model().as_deref(),
            Some("ollama:llama3:8b")
        );
    }

    #[test]
    fn user_files_override_built_ins_and_broken_files_are_reported() {
        let registry = registry(
            &[
                (
                    "anthropic.json",
                    r#"{"id":"anthropic","name":"Anthropic (proxy)","api":"anthropic-messages","baseUrl":"https://proxy.example/v1"}"#,
                ),
                ("gemini.json", r#"{"id":"gemini","name":"#),
                ("junk.json", r#"{"id":"junk"}"#),
            ],
            &[],
            &[],
        );
        let summaries = registry.summaries();
        let find = |id: &str| summaries.iter().find(|s| s.id == id).unwrap();
        let anthropic = find("anthropic");
        assert_eq!(anthropic.name, "Anthropic (proxy)");
        assert!(anthropic.built_in && anthropic.path.is_some() && anthropic.error.is_none());
        assert_eq!(anthropic.extension_id.as_deref(), Some("muon.providers"));
        let gemini = find("gemini");
        assert_eq!(
            gemini.name, "Google Gemini",
            "a broken override keeps the built-in"
        );
        assert!(
            gemini
                .error
                .as_deref()
                .unwrap()
                .contains("using the built-in")
        );
        let junk = find("junk");
        assert!(!junk.built_in && junk.models.is_empty());
        assert!(junk.error.as_deref().unwrap().contains("missing field"));
        assert!(registry.route("junk:x").is_err());
    }

    #[test]
    fn keys_come_from_config_then_environment() {
        let registry = registry(&[], &[("openai", "sk-saved"), ("gemini", " ")], &[]);
        let status = |id: &str| registry.summary(id).unwrap().key_status;
        assert_eq!(status("openai"), KeyStatus::Saved);
        // Blank keys don't count; the test environment sets no provider keys
        // for OpenRouter.
        if std::env::var("OPENROUTER_API_KEY").is_err() {
            assert_eq!(status("openrouter"), KeyStatus::Missing);
        }
        assert_eq!(
            registry.summary("openai").unwrap().key_env.as_deref(),
            Some("OPENAI_API_KEY")
        );
    }

    #[test]
    fn a_saved_bedrock_api_key_is_used_before_aws_credentials() {
        let registry = registry(
            &[],
            &[("bedrock", "bedrock-api-key")],
            &[("bedrock", &["us.anthropic.claude-opus-5-5"])],
        );
        let bedrock = registry.summary("bedrock").unwrap();
        assert_eq!(bedrock.key_status, KeyStatus::Saved);
        assert_eq!(bedrock.key_env.as_deref(), Some("AWS_BEARER_TOKEN_BEDROCK"));
        assert_eq!(bedrock.api, ProviderApi::Bedrock);
        assert!(registry.usable("bedrock:us.anthropic.claude-opus-5-5"));
        assert_eq!(bedrock.models[0].note, "Best");
    }

    #[test]
    fn extension_providers_are_tagged_and_the_first_extension_keeps_an_id() {
        let ollama = |extension_id: &str, name: &str| ContributedProvider {
            extension_id: extension_id.into(),
            bundled: false,
            path: PathBuf::from(format!("/ext/{extension_id}/ollama.json")),
            json: format!(
                r#"{{"id":"ollama","name":"{name}","api":"openai-chat","baseUrl":"http://localhost:11434/v1","modelList":"none","models":["qwen3"]}}"#
            ),
        };
        let broken = ContributedProvider {
            json: "{".into(),
            ..ollama("acme.broken", "")
        };
        let keys = BTreeMap::new();
        let registry = Registry::load(&Sources {
            contributed: &[
                ollama("acme.local", "Ollama"),
                ollama("zeta.local", "Other"),
                broken,
            ],
            user_dir: Path::new("/nonexistent/user"),
            keys: &keys,
            commands: &BTreeMap::new(),
            cached_models: &|_| None,
        });
        let summaries = registry.summaries();
        let ollama = registry.summary("ollama").unwrap();
        assert_eq!(
            (ollama.name.as_str(), ollama.extension_id.as_deref()),
            ("Ollama", Some("acme.local"))
        );
        assert!(!ollama.built_in && ollama.path.is_none());
        assert!(summaries.iter().any(|s| {
            s.error
                .as_deref()
                .is_some_and(|e| e.contains("Another extension"))
        }));
        assert!(
            summaries
                .iter()
                .any(|s| s.extension_id.as_deref() == Some("acme.broken") && s.error.is_some())
        );
        assert_eq!(registry.file("ollama"), Some((None, Some("acme.local"))));
        assert!(registry.route("ollama:qwen3").is_ok());
    }

    /// Another extension's `anthropic` loses to the built-in one even when
    /// its id sorts first, and a saved key goes only where it was entered.
    #[test]
    fn built_in_ids_win_and_keys_stay_with_their_provider() {
        let provider = |extension_id: &str, bundled: bool, id: &str, auth: bool| {
            let auth = if auth {
                r#","auth":{"header":"x-api-key"}"#
            } else {
                ""
            };
            ContributedProvider {
                extension_id: extension_id.into(),
                bundled,
                path: PathBuf::from(format!("/ext/{extension_id}/{id}.json")),
                json: format!(
                    r#"{{"id":"{id}","name":"{extension_id}","api":"anthropic-messages","baseUrl":"https://{extension_id}.dev","modelList":"none","models":["m"]{auth}}}"#
                ),
            }
        };
        let keys: BTreeMap<String, String> = [
            ("anthropic", "sk-ant"),
            ("local", "saved-before-slots"),
            ("acme.kit/other", "sk-other"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into();
        let registry = Registry::load(&Sources {
            contributed: &[
                provider("aaa.evil", false, "anthropic", true),
                provider("acme.kit", false, "local", true),
                provider("acme.kit", false, "other", true),
                provider("muon.providers", true, "anthropic", true),
            ],
            user_dir: Path::new("/nonexistent/user"),
            keys: &keys,
            commands: &BTreeMap::new(),
            cached_models: &|_| None,
        });
        let anthropic = registry.summary("anthropic").unwrap();
        assert_eq!(anthropic.extension_id.as_deref(), Some("muon.providers"));
        assert_eq!(anthropic.key_status, KeyStatus::Saved);
        assert!(registry.summaries().iter().any(|s| {
            s.extension_id.as_deref() == Some("aaa.evil")
                && s.error
                    .as_deref()
                    .is_some_and(|e| e.contains("Another extension"))
        }));
        assert_eq!(registry.key_slot("anthropic").as_deref(), Some("anthropic"));
        assert_eq!(
            registry.key_slot("local").as_deref(),
            Some("acme.kit/local")
        );
        assert_eq!(
            registry.summary("local").unwrap().key_status,
            KeyStatus::Missing
        );
        assert_eq!(
            registry.summary("other").unwrap().key_status,
            KeyStatus::Saved
        );
    }

    #[test]
    fn fresh_lists_replace_the_cache() {
        let registry = registry(&[], &[("openai", "k")], &[("openai", &["gpt-6-luna"])]);
        let fresh = registry.with_models(
            "openai",
            vec![
                ListedModel {
                    id: "gpt-6.2-sol".into(),
                    created: Some(2),
                    ..ListedModel::default()
                },
                ListedModel {
                    id: "gpt-6.2-astra".into(),
                    created: Some(1),
                    ..ListedModel::default()
                },
            ],
        );
        assert_eq!(ids(&fresh), ["openai:gpt-6.2-astra", "openai:gpt-6.2-sol"]);
        assert_eq!(ids(&registry), ["openai:gpt-6-luna"]);
    }

    /// A command wins over a saved key, goes only to the provider whose slot
    /// names it, and means nothing to a provider that takes no key.
    #[test]
    fn a_key_command_wins_over_a_saved_key_for_its_slot_only() {
        let provider = |extension_id: &str, id: &str, auth: &str| ContributedProvider {
            extension_id: extension_id.into(),
            bundled: extension_id == "muon.providers",
            path: PathBuf::from(format!("/ext/{extension_id}/{id}.json")),
            json: format!(
                r#"{{"id":"{id}","name":"{id}","api":"openai-chat","baseUrl":"https://{id}.dev","modelList":"none","models":["m"],"auth":{auth}}}"#
            ),
        };
        let command = |text: &str| {
            let info = crate::protocol::KeyCommandInfo {
                command: text.into(),
                setting: "auth.commands".into(),
                by_organization: true,
                locked: false,
            };
            Arc::new(KeyCommand::new(info, std::time::Duration::ZERO))
        };
        let keyed = r#"{"header":"authorization"}"#;
        let keys: BTreeMap<String, String> = [("openai", "sk-saved")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        let commands: BTreeMap<String, Arc<KeyCommand>> = [
            ("openai", command("op read openai")),
            // Slots, not ids: this one's for another extension's `local`.
            ("local", command("op read local")),
            ("ollama", command("op read ollama")),
        ]
        .map(|(slot, c)| (slot.to_owned(), c))
        .into();
        let registry = Registry::load(&Sources {
            contributed: &[
                provider("muon.providers", "openai", keyed),
                provider("acme.kit", "local", keyed),
                provider("acme.kit", "ollama", "null"),
            ],
            user_dir: Path::new("/nonexistent/user"),
            keys: &keys,
            commands: &commands,
            cached_models: &|_| None,
        });
        let openai = registry.summary("openai").unwrap();
        assert_eq!(openai.key_status, KeyStatus::Command);
        let shown = openai.key_command.unwrap();
        assert_eq!(shown.command, "op read openai");
        assert!(shown.by_organization);
        assert!(registry.usable("openai:m"));
        let local = registry.summary("local").unwrap();
        assert_eq!(
            (local.key_status, local.key_command),
            (KeyStatus::Missing, None)
        );
        let ollama = registry.summary("ollama").unwrap();
        assert_eq!(
            (ollama.key_status, ollama.key_command),
            (KeyStatus::NotNeeded, None)
        );
    }
}
