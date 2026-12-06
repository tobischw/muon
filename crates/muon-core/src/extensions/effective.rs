//! The effective set: what the active extensions contribute in one project,
//! merged by the precedence rules in §9 and with variables substituted.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use super::USER_MCP;
use super::contributions;
use super::external_agents::{self, ExternalAgentSpec};
use super::manifest::{Manifest, McpServerDecl};
use super::registry::Extension;
use super::runner_profiles;
use super::sharing;
use super::subst::{self, Vars};
use super::validate::Package;
use crate::hooks::{self, FailClosed, HookAction, HookOrigin, HookSpec};
use crate::mcp::project_file::is_muon_key_name;
use crate::mcp::secrets::SecretStore;
use crate::mcp::{self, ServerOrigin, ServerSpec, ServerTransport};
use crate::preferences::{Prefs, keys};
use crate::prompt::Role;
use crate::protocol::{
    InstructionRole, PresetContribution, RunnerProfile, TeamInfo, UiContributions,
};
use crate::provider::{ModelProfile, ServerToolRequest};

/// All enabled extensions' instructions together, at most (§5).
pub const MAX_TOTAL_INSTRUCTION_BYTES: usize = 32 * 1024;

/// What the active extensions contribute, already validated, merged and
/// with `${setting:}`, `${env:}` and `${extensionPath}` substituted where
/// the text is data (never in hook command lines; see `subst`).
#[derive(Debug, Default)]
pub struct EffectiveSet {
    skills_roots: Vec<ExtensionSkillRoot>,
    instructions: Vec<ExtensionInstruction>,
    writing_style: Option<String>,
    providers: Vec<ExtensionProvider>,
    mcp_servers: Vec<ServerSpec>,
    /// Servers left out of threads whose model has this provider tool.
    mcp_servers_unless: HashMap<String, String>,
    provider_tools: Vec<ExtensionProviderTool>,
    hooks: Vec<HookSpec>,
    presets: Vec<ExtensionPreset>,
    model_profiles: Vec<ExtensionModelProfile>,
    external_agents: Vec<ExternalAgentSpec>,
    teams: Vec<TeamInfo>,
    runner_profiles: Vec<RunnerProfile>,
    ui: UiContributions,
    problems: Vec<(String, String)>,
}

impl EffectiveSet {
    /// Skill folders, lowest precedence first among themselves: installed
    /// and dev extensions by id, then bundled ones by id.
    pub fn skills_roots(&self) -> &[ExtensionSkillRoot] {
        &self.skills_roots
    }

    /// Instruction blocks for an agent of `role`, sorted by extension id.
    /// The context agent gets none.
    pub fn instructions(&self, role: Role) -> impl Iterator<Item = &ExtensionInstruction> {
        let role = match role {
            Role::Thread => Some(InstructionRole::Thread),
            Role::Subagent => Some(InstructionRole::Subagent),
            Role::Context | Role::Scout => None,
        };
        self.instructions
            .iter()
            .filter(move |i| role.is_some_and(|role| i.roles.contains(&role)))
    }

    /// The text of the style `building.writingStyle` picks; `None` for "none".
    pub fn writing_style(&self) -> Option<&str> {
        self.writing_style.as_deref()
    }

    /// Provider definitions, by extension id. The user's own files override them.
    pub fn providers(&self) -> &[ExtensionProvider] {
        &self.providers
    }

    pub fn mcp_servers(&self) -> &[ServerSpec] {
        &self.mcp_servers
    }

    /// The provider tool (e.g. `webFetch`) that makes the server `name`
    /// unneeded: threads whose model has it natively don't get the server.
    pub fn mcp_server_unless(&self, name: &str) -> Option<&str> {
        self.mcp_servers_unless.get(name).map(String::as_str)
    }

    /// Provider tools to turn on (web search), each once, by extension id.
    pub fn provider_tools(&self) -> &[ExtensionProviderTool] {
        &self.provider_tools
    }

    /// Command hooks from manifests, in install order (bundled first). Code
    /// hooks register at runtime and are added by the engine.
    pub fn hooks(&self) -> &[HookSpec] {
        &self.hooks
    }

    /// Agents outside Muon that can be @-mentioned into threads, by extension id.
    pub fn external_agents(&self) -> &[ExternalAgentSpec] {
        &self.external_agents
    }

    /// Permission presets, applied only when the user asks.
    pub fn presets(&self) -> &[ExtensionPreset] {
        &self.presets
    }

    /// Model profiles, by extension id; offered as `agent.modelProfile`.
    pub fn model_profiles(&self) -> &[ExtensionModelProfile] {
        &self.model_profiles
    }

    /// Organizations' team profiles, by extension id.
    pub fn teams(&self) -> &[TeamInfo] {
        &self.teams
    }

    /// Defaults for setting up a runner, in the order extensions load.
    pub fn runner_profiles(&self) -> &[RunnerProfile] {
        &self.runner_profiles
    }

    pub fn ui(&self) -> &UiContributions {
        &self.ui
    }

    /// Problems that depend on the set as a whole, as `(extension id,
    /// message)`, e.g. instructions over the shared size budget.
    pub fn problems(&self) -> &[(String, String)] {
        &self.problems
    }
}

/// A skill folder from one extension.
#[derive(Debug, Clone)]
pub struct ExtensionSkillRoot {
    /// The part of the id after the dot; a skill that loses a name clash is
    /// listed as `<extension_name>:<skill>`.
    pub extension_name: String,
    /// A bundled skill is a default: a user or project skill of the same
    /// name replaces it instead of pushing it to `<extension_name>:<skill>`.
    pub bundled: bool,
    pub dir: PathBuf,
}

/// One `instructions` entry whose `when` condition holds.
#[derive(Debug, Clone)]
pub struct ExtensionInstruction {
    pub extension_id: String,
    pub roles: Vec<InstructionRole>,
    pub text: String,
}

/// One provider definition file, in the format of docs/providers.md.
#[derive(Debug, Clone)]
pub struct ExtensionProvider {
    pub extension_id: String,
    /// From a bundled extension: listed as built in, and never removable.
    pub bundled: bool,
    /// For problems that name the file.
    pub path: PathBuf,
    /// The file's text with variables substituted.
    pub json: String,
}

/// A provider tool an active extension turns on, with its options read
/// from the extension's settings.
#[derive(Debug, Clone)]
pub struct ExtensionProviderTool {
    pub extension_id: String,
    pub request: ServerToolRequest,
}

#[derive(Debug, Clone)]
pub struct ExtensionPreset {
    pub extension_id: String,
    pub preset: PresetContribution,
}

/// A model profile from one extension.
#[derive(Debug, Clone)]
pub struct ExtensionModelProfile {
    /// `<extensionId>/<profileId>`, the value `agent.modelProfile` takes.
    pub id: String,
    pub profile: ModelProfile,
}

/// The effective set of `active` extensions (in install order) under
/// `prefs`. `secrets` are the values `user.mcp`'s servers name.
pub fn build(
    active: &[&Extension],
    prefs: &Prefs,
    secrets: &SecretStore,
    generation: u64,
) -> EffectiveSet {
    let mut by_id: Vec<(&Extension, &Package)> = active
        .iter()
        .filter_map(|e| Some((*e, e.usable()?)))
        .collect();
    let in_install_order = by_id.clone();
    by_id.sort_by(|(a, _), (b, _)| a.id.cmp(&b.id));
    let mut set = EffectiveSet {
        writing_style: chosen_style(&by_id, prefs),
        ..EffectiveSet::default()
    };
    set.ui.generation = generation;
    set.skills_roots = skills_roots(&by_id);
    set.instructions = instructions(&by_id, prefs, &mut set.problems);
    for (ext, package) in &by_id {
        let vars = Vars {
            settings: prefs.values(),
            extension_path: &package.dir,
        };
        set.providers.extend(providers(ext, package, &vars));
        let servers = mcp_servers(package, &vars, &set.mcp_servers, secrets, &mut set.problems);
        for (server, unless) in servers {
            if let Some(tool) = unless {
                set.mcp_servers_unless.insert(server.name.clone(), tool);
            }
            set.mcp_servers.push(server);
        }
        for request in provider_tools(&package.manifest, prefs) {
            if !set
                .provider_tools
                .iter()
                .any(|t| t.request.name == request.name)
            {
                set.provider_tools.push(ExtensionProviderTool {
                    extension_id: ext.id.clone(),
                    request,
                });
            }
        }
        set.presets.extend(
            contributions::presets(&package.manifest)
                .into_iter()
                .map(|preset| ExtensionPreset {
                    extension_id: ext.id.clone(),
                    preset,
                }),
        );
        set.model_profiles
            .extend(
                package
                    .manifest
                    .contributes
                    .model_profiles
                    .iter()
                    .map(|profile| ExtensionModelProfile {
                        id: format!("{}/{}", ext.id, profile.id),
                        profile: profile.clone(),
                    }),
            );
        set.external_agents.extend(external_agents::from_manifest(
            &ext.id,
            &package.manifest.contributes.external_agents,
            &vars,
            &package.dir,
            &mut set.problems,
        ));
        set.teams
            .extend(sharing::teams(&ext.id, &package.manifest.contributes));
        set.runner_profiles.extend(runner_profiles::profiles(
            &ext.id,
            &package.manifest.contributes,
        ));
        add_ui(&mut set.ui, ext, package);
    }
    for (_, package) in &in_install_order {
        let vars = Vars {
            settings: prefs.values(),
            extension_path: &package.dir,
        };
        set.hooks.extend(hook_specs(&package.manifest, &vars));
    }
    set
}

fn chosen_style(by_id: &[(&Extension, &Package)], prefs: &Prefs) -> Option<String> {
    let (extension, style) = prefs.str(keys::WRITING_STYLE).split_once('/')?;
    by_id
        .iter()
        .find(|(ext, _)| ext.id == extension)
        .and_then(|(_, package)| package.writing_styles.get(style))
        .map(|text| text.trim().to_owned())
}

fn skills_roots(by_id: &[(&Extension, &Package)]) -> Vec<ExtensionSkillRoot> {
    let (bundled, others): (Vec<_>, Vec<_>) = by_id.iter().partition(|(ext, _)| ext.is_bundled());
    others
        .into_iter()
        .chain(bundled)
        .flat_map(|(ext, package)| {
            package.skills.iter().map(|skill| ExtensionSkillRoot {
                extension_name: package.manifest.name().to_owned(),
                bundled: ext.is_bundled(),
                dir: skill.dir.clone(),
            })
        })
        .collect()
}

fn instructions(
    by_id: &[(&Extension, &Package)],
    prefs: &Prefs,
    problems: &mut Vec<(String, String)>,
) -> Vec<ExtensionInstruction> {
    let mut all = Vec::new();
    let mut total = 0;
    for (ext, package) in by_id {
        let own: Vec<ExtensionInstruction> = package
            .manifest
            .contributes
            .instructions
            .iter()
            .filter(|decl| {
                decl.when
                    .as_ref()
                    .is_none_or(|when| prefs.values().get(&when.setting) == Some(&when.expected()))
            })
            .filter_map(|decl| {
                Some(ExtensionInstruction {
                    extension_id: ext.id.clone(),
                    roles: decl.roles(),
                    text: package.instructions.get(&decl.id)?.trim().to_owned(),
                })
            })
            .collect();
        let size: usize = own.iter().map(|i| i.text.len()).sum();
        if total + size > MAX_TOTAL_INSTRUCTION_BYTES {
            problems.push((
                ext.id.clone(),
                format!(
                    "contributes.instructions: skipped, because all extensions' instructions together would pass {} KB",
                    MAX_TOTAL_INSTRUCTION_BYTES / 1024
                ),
            ));
            continue;
        }
        total += size;
        all.extend(own);
    }
    all
}

fn providers(ext: &Extension, package: &Package, vars: &Vars) -> Vec<ExtensionProvider> {
    package
        .providers
        .iter()
        .filter_map(|(path, text)| {
            let mut def: serde_json::Value = serde_json::from_str(text).ok()?;
            vars.apply_json(&mut def);
            Some(ExtensionProvider {
                extension_id: ext.id.clone(),
                bundled: ext.is_bundled(),
                path: path.clone(),
                json: def.to_string(),
            })
        })
        .collect()
}

/// The known provider tools `m` asks for, with options from its settings
/// (the user's value, else the setting's default).
fn provider_tools(m: &Manifest, prefs: &Prefs) -> Vec<ServerToolRequest> {
    let setting = |key: Option<&String>| -> Option<&serde_json::Value> {
        let key = key?;
        prefs.values().get(key).or_else(|| {
            let decl = m.contributes.settings.iter().find(|s| &s.key == key)?;
            Some(&decl.default)
        })
    };
    let strings = |value: Option<&serde_json::Value>| -> Vec<String> {
        value
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| Some(v.as_str()?.trim().to_owned()))
            .filter(|v| !v.is_empty())
            .collect()
    };
    m.contributes
        .provider_tools
        .iter()
        .filter(|decl| crate::provider::SERVER_TOOL_NAMES.contains(&decl.name()))
        .map(|decl| {
            let options = decl.options();
            ServerToolRequest {
                name: decl.name().to_owned(),
                max_uses: setting(options.and_then(|o| o.max_uses.as_ref()))
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0),
                allowed_domains: strings(setting(options.and_then(|o| o.allowed_domains.as_ref()))),
                blocked_domains: strings(setting(options.and_then(|o| o.blocked_domains.as_ref()))),
            }
        })
        .collect()
}

/// A server key another extension already took becomes `<extName>_<server>`.
/// Each server comes with the provider tool that makes it unneeded, if any.
/// `user.mcp`'s servers get their `${secret:}` values; one whose secret
/// isn't saved is left out, with a problem.
fn mcp_servers(
    package: &Package,
    vars: &Vars,
    taken: &[ServerSpec],
    secrets: &SecretStore,
    problems: &mut Vec<(String, String)>,
) -> Vec<(ServerSpec, Option<String>)> {
    let m = &package.manifest;
    let taken: HashSet<&str> = taken.iter().map(|s| s.name.as_str()).collect();
    m.contributes
        .mcp_servers
        .iter()
        .filter_map(|(key, decl)| {
            let name = if taken.contains(key.as_str()) {
                format!("{}_{key}", m.name())
            } else {
                key.clone()
            };
            let transport = if decl.is_http() {
                ServerTransport::Http {
                    url: vars.apply(decl.url.as_deref().unwrap_or_default()),
                    headers: decl
                        .headers
                        .iter()
                        .map(|(k, v)| (k.clone(), vars.apply(v)))
                        .collect(),
                }
            } else {
                ServerTransport::Stdio {
                    command: vars.apply(decl.command.as_deref().unwrap_or_default()),
                    args: decl.args.iter().map(|a| vars.apply(a)).collect(),
                    env: decl
                        .env
                        .iter()
                        .map(|(k, v)| (k.clone(), vars.apply(v)))
                        .collect(),
                    requires: decl.requires.clone(),
                }
            };
            let transport = if m.id == USER_MCP {
                // Muon checks this when a server is added; a file from
                // before that check might still name a key.
                if let Some(name) = protected_reference(decl) {
                    problems.push((
                        m.id.clone(),
                        format!("mcpServers.{key}: reads ${name}, one of Muon's own keys; remove the server and add it again with a secret"),
                    ));
                    return None;
                }
                let own = secrets.get(&mcp::secrets::all_projects_owner(key));
                match with_secrets(transport, own) {
                    Ok(transport) => transport,
                    Err(message) => {
                        problems.push((m.id.clone(), format!("mcpServers.{key}: {message}")));
                        return None;
                    }
                }
            } else {
                transport
            };
            let spec = ServerSpec {
                name,
                origin: ServerOrigin::Extension(m.id.clone()),
                transport,
                read_only_tools: decl.read_only_tools.clone(),
                timeout: decl
                    .timeout_seconds
                    .map_or(mcp::DEFAULT_TIMEOUT, Duration::from_secs)
                    .min(mcp::MAX_TIMEOUT),
            };
            Some((spec, decl.unless_provider_tool.clone()))
        })
        .collect()
}

/// The first variable holding one of Muon's own keys that `decl` reads.
fn protected_reference(decl: &McpServerDecl) -> Option<&str> {
    decl.command
        .iter()
        .chain(&decl.args)
        .chain(decl.env.values())
        .chain(&decl.url)
        .chain(decl.headers.values())
        .flat_map(|text| subst::env_references(text))
        .find(|name| is_muon_key_name(name))
}

/// Secrets are only ever env and header values (`mcp::secrets::check_placement`).
fn with_secrets(
    transport: ServerTransport,
    values: Option<&BTreeMap<String, String>>,
) -> Result<ServerTransport, String> {
    let resolve = |map: BTreeMap<String, String>| -> Result<BTreeMap<String, String>, String> {
        map.into_iter()
            .map(|(k, v)| Ok((k, mcp::secrets::resolve(&v, values)?)))
            .collect()
    };
    Ok(match transport {
        ServerTransport::Stdio {
            command,
            args,
            env,
            requires,
        } => ServerTransport::Stdio {
            command,
            args,
            env: resolve(env)?,
            requires,
        },
        ServerTransport::Http { url, headers } => ServerTransport::Http {
            url,
            headers: resolve(headers)?,
        },
    })
}

/// Command lines are shell text, so they're never substituted: the
/// extension's settings and folder reach them as environment variables.
fn hook_specs(m: &Manifest, vars: &Vars) -> Vec<HookSpec> {
    let env = subst::shell_env(
        m.contributes
            .settings
            .iter()
            .map(|s| (s.key.as_str(), &s.default)),
        vars.settings,
        vars.extension_path,
    );
    m.contributes
        .hooks
        .iter()
        .flat_map(|(event, groups)| {
            let env = &env;
            groups.iter().flat_map(move |group| {
                group.hooks.iter().map(move |hook| HookSpec {
                    event: *event,
                    matcher: group.matcher.clone().filter(|m| !m.is_empty()),
                    origin: HookOrigin::Extension(m.id.clone()),
                    action: HookAction::Command {
                        command: hook.command.clone(),
                    },
                    extension_dir: Some(vars.extension_path.to_path_buf()),
                    env: env.clone(),
                    timeout: hook
                        .timeout
                        .map_or(hooks::DEFAULT_TIMEOUT, Duration::from_secs)
                        .min(hooks::MAX_TIMEOUT),
                    fail_closed: (!hook.fail_closed.is_empty())
                        .then(|| FailClosed(hook.fail_closed.clone())),
                    scripts: Default::default(),
                })
            })
        })
        .collect()
}

fn add_ui(ui: &mut UiContributions, ext: &Extension, package: &Package) {
    let m = &package.manifest;
    let commands = contributions::commands(m);
    ui.composer_actions
        .extend(contributions::composer_actions(m, &commands));
    ui.task_list_actions
        .extend(contributions::task_list_actions(m, &commands));
    ui.commands.extend(commands);
    ui.themes.extend(contributions::themes(m));
    ui.editor_themes
        .extend(contributions::editor_themes(package));
    ui.status_items.extend(contributions::status_items(m));
    ui.previews.extend(contributions::previews(m));
    ui.panels.extend(contributions::panels(m));
    ui.layout_profiles.extend(contributions::layout_profiles(m));
    ui.sharing_presets
        .extend(sharing::presets(&m.id, &m.contributes));
    ui.mains.extend(contributions::main(m));
    ui.granted.insert(m.id.clone(), ext.granted.clone());
}
