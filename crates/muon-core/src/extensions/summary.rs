//! How the Extensions view sees an extension: its list row and its detail
//! page with the Contributions tab.

use super::Extension;
use super::capabilities::{self, mcp_target};
use super::contributions;
use super::manifest::Contributes;
use super::registry::Registry;
use super::state::Overrides;
use super::validate::Package;
use crate::protocol::{
    ContributionSummary, ExtensionDetail, ExtensionStatus, ExtensionSummary,
    InstructionContribution, McpServerContribution, McpTransport, ProviderContribution,
    SkillContribution, WritingStyleContribution,
};

impl Registry {
    /// The list row of `ext` in a project with `overrides`. Runtime
    /// problems and updates are filled in by their owners.
    pub fn summary(&self, ext: &Extension, overrides: &Overrides) -> ExtensionSummary {
        let package = ext.package.as_ref().ok();
        let header = ext.package.as_ref().err();
        let status = if ext.missing {
            ExtensionStatus::Missing
        } else if !ext.problems.is_empty() || package.is_none() {
            ExtensionStatus::Error
        } else if package.is_some_and(|p| p.incompatible.is_some()) {
            ExtensionStatus::Incompatible
        } else if self.is_active(ext, overrides) {
            ExtensionStatus::Active
        } else {
            ExtensionStatus::Disabled
        };
        let mut problems = ext.problems.clone();
        problems.extend(package.and_then(|p| p.incompatible.clone()));
        ExtensionSummary {
            id: ext.id.clone(),
            version: package
                .map(|p| p.manifest.version.clone())
                .or_else(|| header.and_then(|h| h.version.clone()))
                .unwrap_or_default(),
            display_name: ext.display_name(),
            description: package
                .map(|p| p.manifest.description.clone())
                .or_else(|| header.and_then(|h| h.description.clone()))
                .unwrap_or_default(),
            icon: package.and_then(|p| p.icon.clone()),
            categories: package
                .map(|p| p.manifest.categories.clone())
                .unwrap_or_default(),
            source: ext.source.clone(),
            status,
            enabled_globally: ext.enabled_globally,
            project_override: overrides.of(&ext.id),
            problems,
            runtime_problems: Vec::new(),
            update: None,
            reloaded_at: ext.reloaded_at,
            pending_permissions: ext.pending_permissions.clone(),
            by_organization: !ext.is_bundled() && self.managed().lists_extension(&ext.id),
            contributes: package
                .map(|p| contribution_kinds(&p.manifest.contributes))
                .unwrap_or_default(),
            // The engine's, like `runtime_problems`.
            guard_off: None,
        }
    }

    pub fn detail(&self, ext: &Extension, overrides: &Overrides) -> ExtensionDetail {
        let package = ext.package.as_ref().ok();
        let read = |path: &Option<std::path::PathBuf>| {
            path.as_ref().and_then(|p| std::fs::read_to_string(p).ok())
        };
        ExtensionDetail {
            summary: self.summary(ext, overrides),
            readme: package.and_then(|p| read(&p.readme)),
            changelog: package.and_then(|p| read(&p.changelog)),
            capabilities: package
                .map(|p| capabilities::of_package(p))
                .unwrap_or_default(),
            contributions: package.map(|p| contributions(p)).unwrap_or_default(),
        }
    }
}

/// The `contributes` keys the manifest uses, the same kinds a marketplace
/// entry counts (docs/marketplace-protocol.md §3.4). Empty lists and maps
/// aren't serialized, so every key left is a contribution.
fn contribution_kinds(contributes: &Contributes) -> Vec<String> {
    match serde_json::to_value(contributes) {
        Ok(serde_json::Value::Object(kinds)) => kinds.into_iter().map(|(kind, _)| kind).collect(),
        _ => Vec::new(),
    }
}

fn contributions(package: &Package) -> ContributionSummary {
    let m = &package.manifest;
    let c = &m.contributes;
    let commands = contributions::commands(m);
    ContributionSummary {
        skills: package
            .skills
            .iter()
            .map(|s| SkillContribution {
                name: s.name.clone(),
                description: s.description.clone(),
            })
            .collect(),
        instructions: c
            .instructions
            .iter()
            .map(|i| InstructionContribution {
                id: i.id.clone(),
                roles: i.roles(),
                when: i.when.as_ref().map(|w| {
                    let title = c
                        .settings
                        .iter()
                        .find(|s| s.key == w.setting)
                        .map_or(w.setting.as_str(), |s| s.title.as_str());
                    format!("when {title} is {}", w.expected())
                }),
                text: package.instructions.get(&i.id).cloned().unwrap_or_default(),
            })
            .collect(),
        writing_styles: c
            .writing_styles
            .iter()
            .map(|s| WritingStyleContribution {
                id: format!("{}/{}", m.id, s.id),
                title: s.title.clone(),
                description: s.description.clone(),
            })
            .collect(),
        providers: package
            .providers
            .iter()
            .filter_map(|(_, text)| provider(text))
            .collect(),
        mcp_servers: c
            .mcp_servers
            .iter()
            .map(|(name, server)| McpServerContribution {
                name: name.clone(),
                transport: if server.is_http() {
                    McpTransport::Http
                } else {
                    McpTransport::Stdio
                },
                target: mcp_target(server),
                read_only_tools: server.read_only_tools.clone(),
            })
            .collect(),
        composer_actions: contributions::composer_actions(m, &commands),
        task_list_actions: contributions::task_list_actions(m, &commands),
        menus: contributions::menus(m, &commands),
        thread_marks: contributions::thread_marks(m),
        commands,
        settings: contributions::settings(package),
        themes: contributions::themes(m),
        editor_themes: contributions::editor_themes(package),
        previews: contributions::previews(m),
        panels: contributions::panels(m),
        permission_presets: contributions::presets(m),
        layout_profiles: contributions::layout_profiles(m),
        sharing_presets: super::sharing::presets(&m.id, &m.contributes),
        teams: super::sharing::teams(&m.id, &m.contributes),
        runner_profiles: super::runner_profiles::profiles(&m.id, &m.contributes),
        status_items: contributions::status_items(m),
        hooks: contributions::hooks(m),
        external_agents: contributions::external_agents(m),
        main: contributions::main(m),
    }
}

/// A provider file's id, name and listed models.
fn provider(text: &str) -> Option<ProviderContribution> {
    let def: serde_json::Value = serde_json::from_str(text).ok()?;
    let models = def["models"].as_array().map(|ms| {
        ms.iter()
            .filter_map(|m| m.as_str().map(str::to_owned))
            .collect()
    });
    Some(ProviderContribution {
        id: def["id"].as_str()?.to_owned(),
        name: def["name"].as_str().unwrap_or_default().to_owned(),
        models: models.unwrap_or_default(),
    })
}
