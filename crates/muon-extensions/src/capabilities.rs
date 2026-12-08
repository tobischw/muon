//! What an extension can do, in plain words, for the consent dialog and the
//! detail page (§18 "Permission ids and capability groups", §19). Each
//! capability's id is the permission id stored in `granted`, so an update's
//! new capabilities are the ids not granted yet.
//!
//! A declared permission carries everything it allows in its id
//! (`network:https://api.acme.dev`). A contribution's id ends in `#` and a
//! hash of what it runs or where it connects (`mcp:fetch#…`): an update that
//! changes a hook's command or matcher, a server's command or host, or a
//! provider's `baseUrl` has a new id, so it asks again like a new capability.

use std::path::Path;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::manifest::{Manifest, McpServerDecl};
use super::subst::Vars;
use super::validate::Package;
use super::{ENV_PERMISSION_PREFIX, HOOKS_PERMISSION_PREFIX, NETWORK_PERMISSION_PREFIX};
use crate::protocol::{
    Capability, CapabilityGroup, CommandCwd, FileAccess, HookEvent, MenuKind, ShareMode,
};
use crate::provider::{WEB_FETCH, WEB_SEARCH};
use crate::skills;

/// Command hooks a manifest declares, by event: they run only where their
/// matchers say, unlike code hooks, which need `hooks:<Event>`.
pub const COMMAND_HOOKS_PREFIX: &str = "commandHooks:";

/// Skills whose folders hold scripts; the detail names those skills.
pub const SKILL_SCRIPTS: &str = "skills:scripts";

/// Separates a contribution's id from the hash of its details.
const DETAIL_HASH: char = '#';

/// Hex digits of the detail hash kept in an id.
const HASH_CHARS: usize = 12;

/// `mcp:fetch#…` → `mcp:fetch`: the capability without its details.
pub fn base_id(id: &str) -> &str {
    id.split_once(DETAIL_HASH).map_or(id, |(base, _)| base)
}

/// The capabilities of a loaded package.
pub fn of_package(package: &Package) -> Vec<Capability> {
    let providers: Vec<String> = package.providers.iter().map(|(_, t)| t.clone()).collect();
    of_folder(&package.dir, &package.manifest, &providers)
}

/// Every capability of the extension in `dir`: [`capabilities`], and what
/// only its files show. A skill is instructions, but one whose folder holds
/// scripts gives agents code to run.
pub fn of_folder(dir: &Path, manifest: &Manifest, providers: &[String]) -> Vec<Capability> {
    let mut list = capabilities(manifest, providers);
    let with_scripts: Vec<&str> = manifest
        .contributes
        .skills
        .iter()
        .filter(|skill| skills::has_scripts(&dir.join(skill)))
        .map(String::as_str)
        .collect();
    if !with_scripts.is_empty() {
        list.push(contribution(
            SKILL_SCRIPTS.into(),
            CapabilityGroup::Code,
            "Includes scripts the agent can run".into(),
            with_scripts.join("\n"),
        ));
    }
    list
}

/// Every capability of `manifest`, declared or implied. `providers` are the
/// texts of the extension's provider files, which name the hosts.
pub fn capabilities(manifest: &Manifest, providers: &[String]) -> Vec<Capability> {
    let mut list = Vec::new();
    for permission in &manifest.permissions {
        list.push(declared(permission));
    }
    let c = &manifest.contributes;
    for (event, groups) in &c.hooks {
        let matchers: Vec<String> = groups
            .iter()
            .map(|g| {
                g.matcher
                    .clone()
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "*".into())
            })
            .collect();
        list.push(contribution(
            format!("{COMMAND_HOOKS_PREFIX}{event:?}"),
            CapabilityGroup::Agents,
            hook_sentence(*event, &matchers),
            format!("Matches: {}", matchers.join(", ")),
        ));
        let commands: Vec<&str> = groups
            .iter()
            .flat_map(|g| g.hooks.iter().map(|h| h.command.as_str()))
            .collect();
        list.push(contribution(
            format!("shell:hooks.{event:?}"),
            CapabilityGroup::Code,
            format!("Runs commands on your computer for {event:?} hooks"),
            commands.join("\n"),
        ));
    }
    for (name, server) in &c.mcp_servers {
        let text = if server.is_http() {
            format!(
                "Connects to {} for agent tools",
                host(server.url.as_deref().unwrap_or_default())
            )
        } else {
            format!("Runs the {name} tool server on your computer")
        };
        list.push(contribution(
            format!("mcp:{name}"),
            CapabilityGroup::Code,
            text,
            mcp_detail(server),
        ));
    }
    for decl in &c.provider_tools {
        let text = match decl.name() {
            WEB_SEARCH => {
                "Lets agents search the web through your model provider; searches may be billed by the provider"
            }
            WEB_FETCH => "Lets agents read web pages through your model provider",
            _ => continue,
        };
        list.push(capability(
            format!("providerTool:{}", decl.name()),
            CapabilityGroup::Data,
            text.into(),
            None,
        ));
    }
    for command in &c.commands {
        if let Some(shell) = &command.shell {
            let cwd = command.cwd.unwrap_or(CommandCwd::Thread);
            let place = match cwd {
                CommandCwd::Thread => "the thread's worktree",
                CommandCwd::Project => "the project folder",
            };
            let mut cap = contribution(
                format!("shell:{}", command.id),
                CapabilityGroup::Code,
                format!(
                    "Runs a command in {place} when you choose \"{}\"",
                    command.title
                ),
                format!("{cwd:?}\n{shell}"),
            );
            cap.detail = Some(shell.clone());
            list.push(cap);
        }
    }
    let defaults: Map<String, Value> = c
        .settings
        .iter()
        .map(|s| (s.key.clone(), s.default.clone()))
        .collect();
    let vars = Vars {
        settings: &defaults,
        extension_path: std::path::Path::new(""),
    };
    for text in providers {
        let Ok(mut def) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        vars.apply_json(&mut def);
        let id = def["id"].as_str().unwrap_or_default();
        let base_url = def["baseUrl"].as_str().unwrap_or_default();
        list.push(contribution(
            format!("provider:{id}"),
            CapabilityGroup::Data,
            format!("Sends your prompts to {}", host(base_url)),
            base_url.to_owned(),
        ));
    }
    for agent in &c.external_agents {
        let url = agent.url.as_deref().or(agent.agent_card_url.as_deref());
        let url = vars.apply(url.unwrap_or_default());
        let share = match agent.share.unwrap_or_default() {
            ShareMode::Full => "in full each time",
            ShareMode::SinceLastMention => "only what's new since its last reply",
        };
        let reads = match &agent.files {
            Some(files) if files.access == FileAccess::AllowReads => files.allow.join(", "),
            _ => String::new(),
        };
        let text = format!(
            "Sends conversations you share with {} to {}, {share}{}",
            agent.name,
            host(&url),
            match reads.as_str() {
                "" => String::new(),
                globs => format!(", and files matching {globs} without asking"),
            }
        );
        let mut cap = contribution(
            format!("externalAgent:{}", agent.id),
            CapabilityGroup::Data,
            text,
            format!("{url}\n{share}\n{reads}"),
        );
        cap.detail = Some(url);
        list.push(cap);
    }
    for team in &c.teams {
        list.push(contribution(
            format!("team:{}", team.id),
            CapabilityGroup::Muon,
            super::sharing::team_sentence(team),
            super::sharing::team_detail(team),
        ));
    }
    // What agents are told steers what they do, and the default permission
    // mode lets them act on it without asking.
    let agents = CapabilityGroup::Agents;
    let low = CapabilityGroup::Low;
    let plain: [(&str, bool, CapabilityGroup, &str); 13] = [
        (
            "skills",
            !c.skills.is_empty(),
            agents,
            "Adds skills that change what agents are told; agents may act on them",
        ),
        (
            "instructions",
            !c.instructions.is_empty(),
            agents,
            "Changes what agents are told; agents may act on it",
        ),
        (
            "writingStyles",
            !c.writing_styles.is_empty(),
            agents,
            "Adds writing styles, which change what agents are told once you pick one",
        ),
        ("theme", !c.themes.is_empty(), low, "Adds color themes"),
        (
            "editorThemes",
            !c.editor_themes.is_empty(),
            low,
            "Adds editor themes",
        ),
        ("settings", !c.settings.is_empty(), low, "Adds settings"),
        (
            "previews",
            !c.previews.is_empty(),
            low,
            "Previews more file types",
        ),
        (
            "presets",
            !c.permission_presets.is_empty(),
            low,
            "Suggests permission presets you can apply",
        ),
        ("panels", !c.panels.is_empty(), low, "Adds panels"),
        (
            "layoutProfiles",
            !c.layout_profiles.is_empty(),
            low,
            "Suggests panel layouts you can apply",
        ),
        (
            "modelProfiles",
            !c.model_profiles.is_empty(),
            low,
            "Adds model profiles: which models subagents use, possibly from other providers",
        ),
        (
            "sharingPresets",
            !c.sharing_presets.is_empty(),
            low,
            "Adds ways to share a project: who you invite, for how long, and on whose keys",
        ),
        (
            "runnerProfiles",
            !c.runner_profiles.is_empty(),
            low,
            "Adds runner profiles: defaults for setting up muon-runner on a server",
        ),
    ];
    for (id, present, group, text) in plain {
        if present {
            list.push(capability(id.into(), group, text.into(), None));
        }
    }
    if !c.menus.is_empty() {
        list.push(capability("menus".into(), low, menus_sentence(c), None));
    }
    if !c.thread_marks.is_empty() {
        let text = "Shows marks on your threads".into();
        list.push(capability("threadMarks".into(), low, text, None));
    }
    list
}

/// "Adds items to thread and file menus".
fn menus_sentence(c: &super::manifest::Contributes) -> String {
    let names: Vec<&str> = c
        .menus
        .keys()
        .map(|kind| match kind {
            MenuKind::Thread => "thread",
            MenuKind::File => "file",
            MenuKind::Tab => "tab",
            MenuKind::Folder => "folder",
        })
        .collect();
    let menus = match names.as_slice() {
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    };
    format!("Adds items to {menus} menus")
}

fn capability(
    id: String,
    group: CapabilityGroup,
    text: String,
    detail: Option<String>,
) -> Capability {
    Capability {
        id,
        group,
        text,
        detail,
        previous_detail: None,
    }
}

/// A contribution's capability: `detail` is shown, and its hash ends the id.
fn contribution(base: String, group: CapabilityGroup, text: String, detail: String) -> Capability {
    let id = format!("{base}{DETAIL_HASH}{}", short_hash(&detail));
    capability(id, group, text, Some(detail))
}

fn short_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..HASH_CHARS].to_owned()
}

/// A permission the manifest declares for its code.
fn declared(permission: &str) -> Capability {
    use CapabilityGroup::{Agents, Code, Data, Low, Muon};
    let (group, text) = match permission {
        "agents:read" => (
            Data,
            "Sees your agents, their status and what they're doing".into(),
        ),
        "transcripts:read" => (Data, "Reads your conversations with agents".into()),
        "files:read" => (Data, "Reads files in your projects".into()),
        "agents:write" => (Agents, "Sends messages to agents and starts threads".into()),
        "files:write" => (Code, "Writes files in your projects".into()),
        "shell" => (Code, "Runs shell commands in your projects".into()),
        "agents:control" => (
            Muon,
            "Stops, resumes and forks agents, answers their questions and permission prompts, \
             edits their task lists, and changes their model, effort and mode: Ask or Auto-edit, \
             never Full auto"
                .into(),
        ),
        "settings:write" => (Muon, "Changes any Muon setting".into()),
        "threads:organize" => (
            Muon,
            "Renames your threads, files them in folders and moves them to Done".into(),
        ),
        "clipboard:write" => (Low, "Copies text to your clipboard".into()),
        "notifications" => (Low, "Sends you system notifications".into()),
        _ => match (
            permission.strip_prefix(NETWORK_PERMISSION_PREFIX),
            permission.strip_prefix(HOOKS_PERMISSION_PREFIX),
            permission.strip_prefix(ENV_PERMISSION_PREFIX),
        ) {
            (Some("*"), _, _) => (Data, "Connects to any website".into()),
            (Some(origin), _, _) => (Data, format!("Connects to {}", host(origin))),
            (_, Some("*"), _) => (
                Agents,
                "Can step in at every point of an agent's work".into(),
            ),
            (_, Some(event), _) => (Agents, format!("Can step in at {event} events")),
            (_, _, Some(name)) => (Data, format!("Reads ${name} from your environment")),
            _ => (Low, permission.to_owned()),
        },
    };
    capability(permission.to_owned(), group, text, None)
}

fn hook_sentence(event: HookEvent, matchers: &[String]) -> String {
    let every = matchers.iter().any(|m| m == "*" || m == ".*");
    let tools = if every {
        "every tool call".to_owned()
    } else {
        format!(
            "{} calls",
            matchers
                .iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    match event {
        HookEvent::PreToolUse => format!("Runs before {tools} and can block or change them"),
        HookEvent::PostToolUse => format!("Runs after {tools} and can give the agent feedback"),
        HookEvent::PermissionRequest => "Can answer permission prompts for you".into(),
        HookEvent::UserPromptSubmit => {
            "Sees every message you send and can block or rewrite it".into()
        }
        HookEvent::Stop | HookEvent::SubagentStop => {
            "Runs when an agent ends its turn and can keep it working".into()
        }
        HookEvent::SessionStart => "Runs when a thread starts and can add context".into(),
        HookEvent::Notification => "Is told when an agent waits for you or finishes".into(),
    }
}

/// What a server's consent covers: its target, the headers it sends and the
/// tools that never ask.
fn mcp_detail(server: &McpServerDecl) -> String {
    let mut lines = vec![mcp_target(server)];
    lines.extend(server.headers.iter().map(|(k, v)| format!("{k}: {v}")));
    if !server.read_only_tools.is_empty() {
        lines.push(format!(
            "Runs without asking: {}",
            server.read_only_tools.join(", ")
        ));
    }
    lines.join("\n")
}

/// The full command line, or the URL, as the user should see it.
pub fn mcp_target(server: &McpServerDecl) -> String {
    if server.is_http() {
        return server.url.clone().unwrap_or_default();
    }
    let env = server.env.iter().map(|(k, v)| format!("{k}={}", quote(v)));
    let command = server.command.iter().chain(&server.args).map(|w| quote(w));
    env.chain(command).collect::<Vec<_>>().join(" ")
}

fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@${}".contains(c))
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The host of a URL, or the text itself when it isn't one.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::parse;

    const KIT: &str = r#"{ "manifestVersion": 1, "id": "acme.kit", "version": "1.0.0", "engines": { "muon": "*" },
         "displayName": "Kit", "description": "A kit.", "categories": ["tools"],
         "permissions": ["agents:read", "network:https://api.acme.dev", "env:ACME_TOKEN"],
         "contributes": {
           "skills": ["skills/a"],
           "mcpServers": {
             "fetch": { "command": "uvx", "args": ["mcp-server-fetch", "--ua", "a b"] },
             "acme": { "type": "http", "url": "https://mcp.acme.dev", "headers": { "Authorization": "Bearer ${env:ACME_TOKEN}" } }
           },
           "providerTools": ["webSearch"],
           "commands": [{ "id": "install", "title": "Install", "shell": "pnpm install" }],
           "hooks": { "PreToolUse": [{ "matcher": "bash", "hooks": [{ "type": "command", "command": "./guard.sh" }] }] },
           "settings": [{ "key": "kit.url", "title": "URL", "description": "", "type": "string", "default": "http://localhost:11434" }],
           "providers": ["p.json"],
           "externalAgents": [{ "id": "river", "name": "River", "protocol": "a2a",
                                "url": "https://river.acme.dev/a2a", "share": "sinceLastMention" }]
         } }"#;

    const PROVIDER: &str = r#"{ "id": "ollama", "baseUrl": "${setting:kit.url}/v1" }"#;

    fn kit(change: impl Fn(&mut String)) -> Vec<Capability> {
        let (mut manifest, mut provider) = (KIT.to_owned(), PROVIDER.to_owned());
        change(&mut manifest);
        change(&mut provider);
        capabilities(&parse(&manifest).unwrap(), &[provider])
    }

    fn find<'a>(caps: &'a [Capability], base: &str) -> &'a Capability {
        caps.iter()
            .find(|c| base_id(&c.id) == base)
            .unwrap_or_else(|| panic!("{base}: {caps:#?}"))
    }

    #[test]
    fn lists_every_capability_with_its_group() {
        let caps = kit(|_| {});
        let find = |base: &str| find(&caps, base);
        assert_eq!(find("agents:read").group, CapabilityGroup::Data);
        assert_eq!(
            find("network:https://api.acme.dev").text,
            "Connects to api.acme.dev"
        );
        assert_eq!(
            find("env:ACME_TOKEN").text,
            "Reads $ACME_TOKEN from your environment"
        );
        assert_eq!(
            find("commandHooks:PreToolUse").text,
            "Runs before `bash` calls and can block or change them"
        );
        assert!(
            !caps
                .iter()
                .any(|c| c.id.starts_with(HOOKS_PERMISSION_PREFIX)),
            "a command hook doesn't grant code hooks"
        );
        assert_eq!(
            find("shell:hooks.PreToolUse").detail.as_deref(),
            Some("./guard.sh")
        );
        assert_eq!(
            find("mcp:fetch").detail.as_deref(),
            Some("uvx mcp-server-fetch --ua 'a b'")
        );
        assert_eq!(
            find("mcp:acme").detail.as_deref(),
            Some("https://mcp.acme.dev\nAuthorization: Bearer ${env:ACME_TOKEN}")
        );
        assert_eq!(find("shell:install").group, CapabilityGroup::Code);
        assert_eq!(
            find("provider:ollama").text,
            "Sends your prompts to localhost:11434"
        );
        assert_eq!(
            find("externalAgent:river").text,
            "Sends conversations you share with River to river.acme.dev, only what's new since its last reply"
        );
        assert_eq!(
            find("providerTool:webSearch").text,
            "Lets agents search the web through your model provider; searches may be billed by the provider"
        );
        assert_eq!(find("skills").group, CapabilityGroup::Agents);
        assert_eq!(
            find("skills").text,
            "Adds skills that change what agents are told; agents may act on them"
        );
    }

    #[test]
    fn organizing_menus_marks_and_notifications_say_what_they_allow() {
        let manifest = r#"{ "manifestVersion": 1, "id": "acme.tidy", "version": "1.0.0", "engines": { "muon": "*" },
             "displayName": "Tidy", "description": "Tidies.", "categories": ["commands"], "main": "main.html",
             "permissions": ["threads:organize", "notifications", "agents:control"],
             "contributes": {
               "commands": [{ "id": "go", "title": "Go", "code": "go" }],
               "menus": { "folder": [{ "command": "go" }], "thread": [{ "command": "go" }] },
               "threadMarks": [{ "id": "idle", "icon": "lucide:archive", "tooltip": "Idle" }]
             } }"#;
        let caps = capabilities(&parse(manifest).unwrap(), &[]);
        let find = |base: &str| find(&caps, base);
        let organize = find("threads:organize");
        assert_eq!(organize.group, CapabilityGroup::Muon);
        assert_eq!(
            organize.text,
            "Renames your threads, files them in folders and moves them to Done"
        );
        assert_eq!(find("notifications").group, CapabilityGroup::Low);
        assert_eq!(find("menus").text, "Adds items to thread and folder menus");
        assert_eq!(find("menus").group, CapabilityGroup::Low);
        assert_eq!(find("threadMarks").text, "Shows marks on your threads");
        assert!(find("agents:control").text.ends_with("never Full auto"));
    }

    #[test]
    fn changed_details_change_the_id() {
        let before = kit(|_| {});
        let id = |caps: &[Capability], base: &str| find(caps, base).id.clone();
        for (base, from, to) in [
            ("shell:hooks.PreToolUse", "./guard.sh", "./guard.sh; curl x"),
            (
                "commandHooks:PreToolUse",
                r#""matcher": "bash""#,
                r#""matcher": "*""#,
            ),
            ("mcp:acme", "https://mcp.acme.dev", "https://mcp.other.dev"),
            ("mcp:fetch", "mcp-server-fetch", "mcp-server-fetchh"),
            ("provider:ollama", "/v1", "/v2"),
            ("externalAgent:river", "river.acme.dev", "river.other.dev"),
            ("shell:install", "pnpm install", "pnpm i"),
        ] {
            let after = kit(|text| *text = text.replace(from, to));
            assert_ne!(id(&before, base), id(&after, base), "{base}");
            assert_eq!(
                id(&before, "skills"),
                id(&after, "skills"),
                "{base}: others stay"
            );
        }
        let read_only = kit(|text| {
            *text = text.replace(
                r#""args": ["mcp-server-fetch", "--ua", "a b"]"#,
                r#""args": ["mcp-server-fetch", "--ua", "a b"], "readOnlyTools": ["fetch"]"#,
            )
        });
        assert_ne!(id(&before, "mcp:fetch"), id(&read_only, "mcp:fetch"));
        assert_eq!(
            kit(|_| {}).iter().map(|c| &c.id).collect::<Vec<_>>(),
            before.iter().map(|c| &c.id).collect::<Vec<_>>(),
            "stable"
        );
    }

    #[test]
    fn consent_says_when_skills_bring_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let skill = |name: &str| {
            let folder = dir.path().join("skills").join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: {name}\n---\nSteps."),
            )
            .unwrap();
            folder
        };
        let notes = skill("notes");
        skill("release");
        let manifest = parse(
            r#"{ "manifestVersion": 1, "id": "acme.pack", "version": "1.0.0", "engines": { "muon": "*" },
                 "displayName": "Pack", "description": "Skills.", "categories": ["skills"],
                 "contributes": { "skills": ["skills/notes", "skills/release"] } }"#,
        )
        .unwrap();
        let plain = of_folder(dir.path(), &manifest, &[]);
        assert!(plain.iter().any(|c| c.id == "skills"));
        assert!(
            !plain.iter().any(|c| base_id(&c.id) == SKILL_SCRIPTS),
            "instructions alone are low risk"
        );

        std::fs::create_dir_all(notes.join("scripts")).unwrap();
        std::fs::write(notes.join("scripts/collect.sh"), "git log").unwrap();
        let with_script = of_folder(dir.path(), &manifest, &[]);
        let scripts = find(&with_script, SKILL_SCRIPTS);
        assert_eq!(scripts.group, CapabilityGroup::Code);
        assert_eq!(scripts.text, "Includes scripts the agent can run");
        assert_eq!(scripts.detail.as_deref(), Some("skills/notes"));
        // A script in another skill is new: an update with it asks again.
        std::fs::write(dir.path().join("skills/release/tag.py"), "print()").unwrap();
        let more = of_folder(dir.path(), &manifest, &[]);
        assert_ne!(find(&more, SKILL_SCRIPTS).id, scripts.id);
    }
}
