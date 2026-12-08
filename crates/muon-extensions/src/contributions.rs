//! A manifest's contributions in their wire form, shared by the effective
//! set (what's active) and the detail page (what an extension offers).

use super::asset_url;
use super::external_agents::host;
use super::manifest::{Manifest, ThemeVariantDecl};
use super::validate::{self, Package};
use crate::protocol::{
    Activation, AppliesTo, CommandAction, CommandContribution, CommandCwd, ComposerAction,
    EditorThemeContribution, ExternalAgentContribution, HookContribution,
    LayoutProfileContribution, MainContribution, MenuContribution, PanelContribution,
    PresetContribution, PreviewContribution, PreviewPriority, SettingSpec, StatusItem,
    TaskListAction, ThemeContribution, ThemeVariant, ThreadMarkContribution,
};

/// Commands with qualified ids (`<extensionId>.<id>`).
pub fn commands(m: &Manifest) -> Vec<CommandContribution> {
    m.contributes
        .commands
        .iter()
        .filter_map(|c| {
            let action = if let Some(command) = &c.shell {
                CommandAction::Shell {
                    command: command.clone(),
                    cwd: c.cwd.unwrap_or(CommandCwd::Thread),
                    confirm: c.confirm.unwrap_or(false),
                }
            } else if let Some(text) = &c.prompt {
                CommandAction::Prompt {
                    text: text.clone(),
                    send: c.send.unwrap_or(true),
                }
            } else if let Some(panel) = &c.panel {
                CommandAction::Panel {
                    panel: panel.clone(),
                }
            } else {
                CommandAction::Code {
                    name: c.code.clone()?,
                }
            };
            Some(CommandContribution {
                id: format!("{}.{}", m.id, c.id),
                extension_id: m.id.clone(),
                title: c.title.clone(),
                category: c.category.clone().unwrap_or_else(|| m.display_name.clone()),
                icon: c.icon.clone(),
                action,
                when: c.when.clone(),
                slash: c.slash.clone(),
            })
        })
        .collect()
}

/// Composer actions; an action without an icon uses its command's.
pub fn composer_actions(m: &Manifest, commands: &[CommandContribution]) -> Vec<ComposerAction> {
    m.contributes
        .composer_actions
        .iter()
        .map(|a| {
            let command = format!("{}.{}", m.id, a.command);
            let icon = a.icon.clone().or_else(|| {
                commands
                    .iter()
                    .find(|c| c.id == command)
                    .and_then(|c| c.icon.clone())
            });
            ComposerAction {
                extension_id: m.id.clone(),
                command,
                icon,
            }
        })
        .collect()
}

/// Task-list buttons; the title and icon default to the command's. Validation
/// makes sure each names a `panel` or `code` command.
pub fn task_list_actions(m: &Manifest, commands: &[CommandContribution]) -> Vec<TaskListAction> {
    m.contributes
        .task_list_actions
        .iter()
        .filter_map(|a| {
            let id = format!("{}.{}", m.id, a.command);
            let command = commands.iter().find(|c| c.id == id)?;
            Some(TaskListAction {
                extension_id: m.id.clone(),
                command: command.id.clone(),
                title: a.title.clone().unwrap_or_else(|| command.title.clone()),
                icon: a.icon.clone().or_else(|| command.icon.clone()),
            })
        })
        .collect()
}

/// Menu items, each with its command's title and icon. Validation makes sure
/// each names a command.
pub fn menus(m: &Manifest, commands: &[CommandContribution]) -> Vec<MenuContribution> {
    m.contributes
        .menus
        .iter()
        .flat_map(|(kind, items)| items.iter().map(move |item| (*kind, item)))
        .filter_map(|(menu, item)| {
            let id = format!("{}.{}", m.id, item.command);
            let command = commands.iter().find(|c| c.id == id)?;
            Some(MenuContribution {
                extension_id: m.id.clone(),
                menu,
                command: command.id.clone(),
                title: command.title.clone(),
                icon: command.icon.clone(),
                when: item.when.clone(),
            })
        })
        .collect()
}

pub fn thread_marks(m: &Manifest) -> Vec<ThreadMarkContribution> {
    m.contributes
        .thread_marks
        .iter()
        .map(|t| ThreadMarkContribution {
            extension_id: m.id.clone(),
            id: t.id.clone(),
            icon: t.icon.clone(),
            tooltip: t.tooltip.clone(),
        })
        .collect()
}

pub fn status_items(m: &Manifest) -> Vec<StatusItem> {
    m.contributes
        .status_items
        .iter()
        .map(|s| StatusItem {
            extension_id: m.id.clone(),
            id: s.id.clone(),
            tooltip: s.tooltip.clone(),
            command: s.command.as_ref().map(|c| format!("{}.{c}", m.id)),
        })
        .collect()
}

/// Themes with qualified ids (`<extensionId>/<id>`).
pub fn themes(m: &Manifest) -> Vec<ThemeContribution> {
    let variant = |v: &Option<ThemeVariantDecl>| {
        v.as_ref().map(|v| ThemeVariant {
            colors: v.colors.clone(),
            editor: v.editor.clone(),
        })
    };
    m.contributes
        .themes
        .iter()
        .map(|t| ThemeContribution {
            id: format!("{}/{}", m.id, t.id),
            extension_id: m.id.clone(),
            title: t.title.clone(),
            light: variant(&t.light),
            dark: variant(&t.dark),
        })
        .collect()
}

/// Editor themes with qualified ids (`<extensionId>/<id>`) and their checked files.
pub fn editor_themes(package: &Package) -> Vec<EditorThemeContribution> {
    let m = &package.manifest;
    m.contributes
        .editor_themes
        .iter()
        .filter_map(|decl| {
            let file = package.editor_themes.get(&decl.id)?;
            Some(EditorThemeContribution {
                id: format!("{}/{}", m.id, decl.id),
                extension_id: m.id.clone(),
                title: decl.title.clone(),
                appearance: decl.appearance,
                format: file.format,
                theme: file.theme.clone(),
            })
        })
        .collect()
}

pub fn previews(m: &Manifest) -> Vec<PreviewContribution> {
    m.contributes
        .previews
        .iter()
        .filter_map(|p| match (&p.renderer, &p.entry) {
            (Some(renderer), _) => Some(PreviewContribution::Mapping {
                extension_id: m.id.clone(),
                extensions: p.extensions.clone(),
                renderer: *renderer,
                language: p.language.clone(),
            }),
            (None, Some(path)) => Some(PreviewContribution::Code {
                extension_id: m.id.clone(),
                id: p.id.clone()?,
                title: p.title.clone()?,
                extensions: p.extensions.clone(),
                entry: asset_url(&m.id, &m.version, path),
                priority: p.priority.unwrap_or(PreviewPriority::Option),
            }),
            (None, None) => None,
        })
        .collect()
}

pub fn panels(m: &Manifest) -> Vec<PanelContribution> {
    m.contributes
        .panels
        .iter()
        .map(|p| PanelContribution {
            extension_id: m.id.clone(),
            id: p.id.clone(),
            title: p.title.clone(),
            icon: p.icon.clone(),
            entry: asset_url(&m.id, &m.version, &p.entry),
            scope: p.scope,
            placement: p.placement,
        })
        .collect()
}

pub fn main(m: &Manifest) -> Option<MainContribution> {
    m.main.as_ref().map(|main| MainContribution {
        extension_id: m.id.clone(),
        entry: asset_url(&m.id, &m.version, main),
        activation: m.activation.unwrap_or(Activation::Lazy),
    })
}

pub fn presets(m: &Manifest) -> Vec<PresetContribution> {
    m.contributes
        .permission_presets
        .iter()
        .map(|p| PresetContribution {
            id: p.id.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
            commands: p.commands.clone(),
            allow_edits: p.allow_edits,
            detect_file: p.detect.as_ref().map(|d| d.file_exists.clone()),
        })
        .collect()
}

/// Layout profiles with qualified ids (`<extensionId>/<id>`).
pub fn layout_profiles(m: &Manifest) -> Vec<LayoutProfileContribution> {
    m.contributes
        .layout_profiles
        .iter()
        .map(|p| LayoutProfileContribution {
            id: format!("{}/{}", m.id, p.id),
            extension_id: m.id.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
            spec: p.spec.clone(),
            detect_files: p.detect.as_ref().map_or_else(Vec::new, |d| d.files.clone()),
        })
        .collect()
}

/// Command hooks as declared, before variables are substituted.
pub fn hooks(m: &Manifest) -> Vec<HookContribution> {
    m.contributes
        .hooks
        .iter()
        .flat_map(|(event, groups)| {
            groups.iter().flat_map(move |group| {
                group.hooks.iter().map(move |hook| HookContribution {
                    event: *event,
                    matcher: group.matcher.clone().filter(|m| !m.is_empty()),
                    command: hook.command.clone(),
                    timeout_seconds: hook
                        .timeout
                        .unwrap_or(crate::hooks::DEFAULT_TIMEOUT.as_secs())
                        as u32,
                })
            })
        })
        .collect()
}

/// External agents with their URLs as written: the endpoint, else the card.
pub fn external_agents(m: &Manifest) -> Vec<ExternalAgentContribution> {
    m.contributes
        .external_agents
        .iter()
        .map(|agent| {
            let url = agent.url.as_ref().or(agent.agent_card_url.as_ref());
            let url = url.cloned().unwrap_or_default();
            ExternalAgentContribution {
                id: agent.id.clone(),
                name: agent.name.clone(),
                description: agent.description.clone().unwrap_or_default(),
                source: host(&url),
                url,
                share: agent.share.unwrap_or_default(),
            }
        })
        .collect()
}

/// Settings in the registry's form, under the extension's display name.
pub fn settings(package: &Package) -> Vec<SettingSpec> {
    let m = &package.manifest;
    m.contributes
        .settings
        .iter()
        .filter_map(|decl| {
            Some(SettingSpec {
                key: decl.key.clone(),
                category: m.display_name.clone(),
                title: decl.title.clone(),
                description: decl.description.clone(),
                kind: validate::setting_kind(decl).ok()?,
                default: decl.default.clone(),
                // The engine reads extension settings for instructions and
                // variables; frames read them through the host API.
                applies_to: AppliesTo::Engine,
                extension_id: Some(m.id.clone()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::parse;
    use crate::protocol::ShareMode;

    #[test]
    fn external_agents_name_their_host_and_share_mode() {
        let manifest = parse(
            r#"{ "manifestVersion": 1, "id": "acme.river", "version": "1.0.0", "engines": { "muon": "*" },
                 "displayName": "River", "description": "River.", "categories": ["agents"],
                 "contributes": { "externalAgents": [
                   { "id": "river", "name": "River", "protocol": "a2a", "description": "Acme's agent.",
                     "agentCardUrl": "https://river.acme.dev/.well-known/agent-card.json" }
                 ] } }"#,
        )
        .unwrap();
        let agents = external_agents(&manifest);
        assert_eq!(agents.len(), 1);
        let river = &agents[0];
        assert_eq!(river.source, "river.acme.dev");
        assert_eq!(
            river.url,
            "https://river.acme.dev/.well-known/agent-card.json"
        );
        assert_eq!(river.share, ShareMode::Full);
        assert_eq!(river.description, "Acme's agent.");
    }

    #[test]
    fn task_list_actions_take_their_commands_title_and_icon() {
        let manifest = parse(
            r#"{ "manifestVersion": 1, "id": "acme.board", "version": "1.0.0", "engines": { "muon": "*" },
                 "displayName": "Board", "description": "Board.", "categories": ["panels"],
                 "contributes": {
                   "panels": [{ "id": "board", "title": "Board", "entry": "board.html", "scope": "thread" }],
                   "commands": [{ "id": "show", "title": "Show board", "icon": "lucide:square-kanban", "panel": "board" }],
                   "taskListActions": [{ "command": "show" }, { "command": "show", "title": "Board", "icon": "lucide:list-checks" }]
                 } }"#,
        )
        .unwrap();
        let actions = task_list_actions(&manifest, &commands(&manifest));
        let shown: Vec<_> = actions
            .iter()
            .map(|a| (a.command.as_str(), a.title.as_str(), a.icon.as_deref()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "acme.board.show",
                    "Show board",
                    Some("lucide:square-kanban")
                ),
                ("acme.board.show", "Board", Some("lucide:list-checks")),
            ]
        );
    }

    #[test]
    fn muon_editor_themes_are_qualified_with_their_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources/extensions/muon.themes");
        let package = validate::load(&dir, validate::Author::Bundled, |_| false)
            .unwrap_or_else(|f| panic!("{:?}", f.problems));
        let themes = editor_themes(&package);
        let ids: Vec<&str> = themes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["muon.themes/muon-light", "muon.themes/muon-dark"]);
        let dark = &themes[1];
        assert_eq!(dark.appearance, crate::protocol::ThemeAppearance::Dark);
        assert_eq!(dark.format, crate::protocol::EditorThemeFormat::Monaco);
        assert_eq!(dark.theme["base"], "vs-dark");
        assert_eq!(dark.theme["colors"]["editor.background"], "#121212");
    }
}
