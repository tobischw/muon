//! Loading an extension folder: parse the manifest, check every rule in §4
//! and §6, and read the files the engine needs. An extension is valid as a
//! whole or not at all, and every problem names its field.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use base64::Engine as _;
use regex::Regex;
use serde_json::Value;

use super::editor_themes::{self, EditorTheme, MAX_EDITOR_THEME_BYTES};
use super::external_agents::ExternalAuth;
use super::manifest::{self, Manifest, SettingDecl, SettingType};
use super::settings;
use super::subst;
use super::when;
use super::{
    CODE_PERMISSIONS, ENV_PERMISSION_PREFIX, HOOKS_PERMISSION_PREFIX, NETWORK_PERMISSION_PREFIX,
    USER_MCP,
};
use crate::mcp::project_file::{insecure_http, is_muon_key_name};
use crate::protocol::{Activation, EnumOption, HookEvent, MenuKind, SettingKind};
use crate::{permissions, skills};

pub const MAX_INSTRUCTION_BYTES: u64 = 8 * 1024;
pub const MAX_SKILL_BYTES: u64 = 64 * 1024;
const MAX_ICON_BYTES: u64 = 256 * 1024;
/// Writing styles are short by nature; this only stops accidents.
const MAX_STYLE_BYTES: u64 = 16 * 1024;
const MAX_HOOK_TIMEOUT_SECONDS: u64 = 600;
/// Items one extension may add to each context menu, and marks it may show.
const MAX_MENU_ITEMS: usize = 4;
const MAX_THREAD_MARKS: usize = 4;
const MAX_TOOLTIP_CHARS: usize = 80;

const CATEGORIES: &[&str] = &[
    "themes",
    "skills",
    "writing",
    "providers",
    "tools",
    "commands",
    "previews",
    "permissions",
    "panels",
    "hooks",
    "other",
];

const COLOR_TOKENS: &[&str] = &[
    "background",
    "foreground",
    "card",
    "card-foreground",
    "popover",
    "popover-foreground",
    "primary",
    "primary-foreground",
    "secondary",
    "secondary-foreground",
    "muted",
    "muted-foreground",
    "accent",
    "accent-foreground",
    "destructive",
    "border",
    "input",
    "ring",
    "status-working",
    "status-waiting",
    "status-done",
    "status-failed",
    "status-idle",
];

/// The `Palette` keys in src/features/inspector/monaco/themes.ts.
const EDITOR_TOKENS: &[&str] = &[
    "background",
    "text",
    "strong",
    "comment",
    "punctuation",
    "type",
    "string",
    "number",
    "lineNumber",
    "activeLineNumber",
    "lineHighlight",
    "selection",
    "inactiveSelection",
    "guide",
    "activeGuide",
    "ink",
    "widget",
    "border",
    "target",
    "inserted",
    "removed",
    "shadow",
];

/// File types the UI already previews (`KIND_BY_EXTENSION` in
/// src/features/preview/kind.ts); a mapping can't take them over.
const BUILTIN_PREVIEW_EXTENSIONS: &[&str] = &[
    "md", "markdown", "mdx", "html", "htm", "svg", "mmd", "mermaid", "png", "jpg", "jpeg", "gif",
    "webp", "avif", "bmp", "ico",
];

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid built-in pattern")
}

static ID: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[a-z0-9][a-z0-9-]{0,38}\.[a-z0-9][a-z0-9-]{0,63}$"));
static LOCAL_ID: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-zA-Z][a-zA-Z0-9-]{0,63}$"));
static COMMAND_ID: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-zA-Z][a-zA-Z0-9]*$"));
/// What follows `/` for a prompt command: like a skill's name, lowercase.
static SLASH_NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-z][a-z0-9-]{0,31}$"));
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-z0-9-]{1,32}$"));
static LUCIDE: LazyLock<Regex> = LazyLock::new(|| regex(r"^lucide:[a-z0-9-]+$"));
static SERVER_NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-zA-Z0-9_-]{1,32}$"));
static FILE_SUFFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-zA-Z0-9._-]+$"));
static CSS_COLOR: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^(#[0-9a-fA-F]{3,8}|(rgb|rgba|hsl|hsla|oklch)\([0-9.%,\s/+-]+\))$"));
static HEX_COLOR: LazyLock<Regex> = LazyLock::new(|| regex(r"^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$"));
static NETWORK_ORIGIN: LazyLock<Regex> = LazyLock::new(|| regex(r"^(\*|https?://[^/\s?#]+)$"));
static ENV_NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"^[A-Za-z_][A-Za-z0-9_]*$"));

/// Whether `name` may key an MCP server: tools are `mcp__<name>__<tool>`.
pub fn is_server_name(name: &str) -> bool {
    SERVER_NAME.is_match(name)
}

/// A name a prompt command can go under after `/`.
pub(super) fn is_slash_name(name: &str) -> bool {
    SLASH_NAME.is_match(name)
}

/// A contribution's own id, like a preset's or a profile's.
pub(super) fn is_local_id(id: &str) -> bool {
    LOCAL_ID.is_match(id)
}

/// A valid extension, with the file contents the engine reads.
#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub skills: Vec<PackagedSkill>,
    /// Instruction id to its text.
    pub instructions: BTreeMap<String, String>,
    /// Writing style id to its text.
    pub writing_styles: BTreeMap<String, String>,
    /// Provider files, unsubstituted, in manifest order.
    pub providers: Vec<(PathBuf, String)>,
    /// Editor theme id to its checked file.
    pub editor_themes: BTreeMap<String, EditorTheme>,
    /// `lucide:<name>` or a `data:` URL.
    pub icon: Option<String>,
    pub readme: Option<PathBuf>,
    pub changelog: Option<PathBuf>,
    /// Why `engines.muon` rules this version of Muon out.
    pub incompatible: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PackagedSkill {
    pub dir: PathBuf,
    pub name: String,
    pub description: String,
}

/// What could be read of an invalid extension, for its list row.
#[derive(Debug, Clone, Default)]
pub struct Header {
    pub id: Option<String>,
    pub version: Option<String>,
    pub display_name: Option<String>,
    pub description: Option<String>,
}

/// Who wrote an extension, which decides the ids and variables it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    /// Shipped in the app's resources: may use the `muon.` publisher and
    /// read Muon's own key variables.
    Bundled,
    /// Written by Muon for the user, like `user.mcp`, from definitions the
    /// user added one by one.
    Muon,
    /// A publisher's, or a folder of the user's.
    Other,
}

#[derive(Debug, Clone)]
pub struct Failure {
    pub header: Header,
    pub problems: Vec<String>,
}

/// Load the extension in `dir`. Only bundled extensions may use the `muon.`
/// publisher, and only Muon may write `user.mcp`. `is_core_setting` names
/// Muon's own settings, which an extension may not declare.
pub fn load(
    dir: &Path,
    author: Author,
    is_core_setting: fn(&str) -> bool,
) -> Result<Package, Failure> {
    let path = dir.join(manifest::FILE_NAME);
    let text = std::fs::read_to_string(&path).map_err(|e| Failure {
        header: Header::default(),
        problems: vec![format!("Can't read {}: {e}", manifest::FILE_NAME)],
    })?;
    let manifest = manifest::parse(&text).map_err(|problem| Failure {
        header: header(&text),
        problems: vec![problem],
    })?;
    let mut check = Checker {
        root: dir,
        author,
        is_core_setting,
        problems: Vec::new(),
        env: manifest
            .permissions
            .iter()
            .filter_map(|p| p.strip_prefix(ENV_PERMISSION_PREFIX))
            .map(str::to_owned)
            .collect(),
    };
    let package = check.package(manifest);
    if check.problems.is_empty() {
        Ok(package)
    } else {
        Err(Failure {
            header: Header {
                id: Some(package.manifest.id),
                version: Some(package.manifest.version),
                display_name: Some(package.manifest.display_name),
                description: Some(package.manifest.description),
            },
            problems: check.problems,
        })
    }
}

/// The identifying fields of a manifest that doesn't parse, where readable.
fn header(text: &str) -> Header {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let field = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    Header {
        id: field("id"),
        version: field("version"),
        display_name: field("displayName"),
        description: field("description"),
    }
}

struct Checker<'a> {
    root: &'a Path,
    author: Author,
    is_core_setting: fn(&str) -> bool,
    problems: Vec<String>,
    /// The environment variables the manifest declares it reads (`env:NAME`).
    env: HashSet<String>,
}

impl Checker<'_> {
    fn problem(&mut self, field: &str, message: impl std::fmt::Display) {
        self.problems.push(format!("{field}: {message}"));
    }

    fn package(&mut self, manifest: Manifest) -> Package {
        self.identity(&manifest);
        let incompatible = self.engines(&manifest);
        let icon = self.icon(&manifest);
        let readme = self.document("readme", manifest.readme.as_deref(), "README.md");
        let changelog = self.document("changelog", manifest.changelog.as_deref(), "CHANGELOG.md");
        self.code(&manifest);
        let own_settings: HashSet<&str> = manifest
            .contributes
            .settings
            .iter()
            .map(|s| s.key.as_str())
            .collect();
        let skills = self.skills(&manifest);
        let instructions = self.instructions(&manifest, &own_settings);
        let writing_styles = self.writing_styles(&manifest);
        let providers = self.providers(&manifest, &own_settings);
        self.mcp_servers(&manifest, &own_settings);
        self.external_agents(&manifest, &own_settings);
        self.provider_tools(&manifest);
        self.commands(&manifest);
        self.settings(&manifest);
        self.themes(&manifest);
        let editor_themes = self.editor_themes(&manifest);
        self.previews(&manifest);
        self.presets(&manifest);
        self.layout_profiles(&manifest);
        for (field, problem) in super::sharing::problems(&manifest.contributes) {
            self.problem(&field, problem);
        }
        for (field, problem) in super::runner_profiles::problems(&manifest.contributes) {
            self.problem(&field, problem);
        }
        self.model_profiles(&manifest);
        self.hooks(&manifest);
        self.chrome(&manifest);
        self.panels(&manifest);
        Package {
            dir: self.root.to_path_buf(),
            skills,
            instructions,
            writing_styles,
            providers,
            editor_themes,
            icon,
            readme,
            changelog,
            incompatible,
            manifest,
        }
    }

    fn identity(&mut self, m: &Manifest) {
        let bundled = self.author == Author::Bundled;
        if m.manifest_version != 1 {
            self.problem("manifestVersion", "must be 1");
        }
        if !ID.is_match(&m.id) {
            self.problem(
                "id",
                format!("\"{}\" must look like publisher.name, in lowercase", m.id),
            );
        } else if m.publisher_id() == "muon" && !bundled {
            self.problem(
                "id",
                "the muon publisher is reserved for built-in extensions",
            );
        } else if m.id == USER_MCP && self.author != Author::Muon {
            self.problem(
                "id",
                format!("{USER_MCP} is kept by Muon for the MCP servers you add"),
            );
        }
        if !m.supersedes.is_empty() && !bundled {
            self.problem(
                "supersedes",
                "only built-in extensions can supersede others",
            );
        }
        for (i, id) in m.supersedes.iter().enumerate() {
            if !ID.is_match(id) || *id == m.id {
                self.problem(
                    &format!("supersedes[{i}]"),
                    format!("\"{id}\" isn't another extension's id"),
                );
            }
        }
        match semver::Version::parse(&m.version) {
            Err(e) => self.problem("version", format!("\"{}\" isn't semver: {e}", m.version)),
            Ok(v) if !v.build.is_empty() => {
                self.problem("version", "build metadata (+…) isn't allowed")
            }
            Ok(_) => {}
        }
        let display_name = m.display_name.trim();
        if display_name.is_empty() || display_name.chars().count() > 40 {
            self.problem("displayName", "must be 1 to 40 characters");
        }
        let description = m.description.trim();
        if description.is_empty() || description.chars().count() > 200 {
            self.problem("description", "must be 1 to 200 characters");
        }
        if m.categories.is_empty() || m.categories.len() > 3 {
            self.problem("categories", "list 1 to 3 categories");
        }
        let mut seen = HashSet::new();
        for (i, category) in m.categories.iter().enumerate() {
            if !CATEGORIES.contains(&category.as_str()) {
                self.problem(
                    &format!("categories[{i}]"),
                    format!("\"{category}\" isn't one of {}", CATEGORIES.join(", ")),
                );
            } else if !seen.insert(category) {
                self.problem(&format!("categories[{i}]"), "listed twice");
            }
        }
        if m.keywords.len() > 10 {
            self.problem("keywords", "at most 10");
        }
        for (i, keyword) in m.keywords.iter().enumerate() {
            if !KEYWORD.is_match(keyword) {
                self.problem(
                    &format!("keywords[{i}]"),
                    "use lowercase letters, digits and '-', at most 32",
                );
            }
        }
        let urls = [
            (
                "publisher.url",
                m.publisher.as_ref().and_then(|p| p.url.as_deref()),
            ),
            ("repository", m.repository.as_deref()),
            ("homepage", m.homepage.as_deref()),
        ];
        for (field, url) in urls {
            if url.is_some_and(|u| !u.starts_with("https://")) {
                self.problem(field, "must be an https:// URL");
            }
        }
        if m.publisher
            .as_ref()
            .is_some_and(|p| p.display_name.trim().is_empty())
        {
            self.problem("publisher.displayName", "must not be empty");
        }
    }

    fn engines(&mut self, m: &Manifest) -> Option<String> {
        let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("crate version");
        match manifest::version_range(&m.engines.muon) {
            Err(e) => {
                self.problem(
                    "engines.muon",
                    format!("\"{}\" isn't a version range: {e}", m.engines.muon),
                );
                None
            }
            Ok(sets) if !sets.iter().any(|req| req.matches(&current)) => {
                Some(format!("Needs Muon {}; this is {current}", m.engines.muon))
            }
            Ok(_) => None,
        }
    }

    fn icon(&mut self, m: &Manifest) -> Option<String> {
        let icon = m.icon.as_deref()?;
        if icon.starts_with("lucide:") {
            if !LUCIDE.is_match(icon) {
                self.problem("icon", "write lucide:<name> with a lowercase icon name");
            }
            return Some(icon.to_owned());
        }
        let mime = match Path::new(icon).extension().and_then(|e| e.to_str()) {
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            _ => {
                self.problem("icon", "must be lucide:<name>, or an .svg or .png file");
                return None;
            }
        };
        let path = self.file("icon", icon, MAX_ICON_BYTES)?;
        let bytes = std::fs::read(&path).ok()?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        Some(format!("data:{mime};base64,{data}"))
    }

    /// The README or CHANGELOG: the named file, or the default when it exists.
    fn document(&mut self, field: &str, named: Option<&str>, default: &str) -> Option<PathBuf> {
        match named {
            Some(path) => self.file(field, path, u64::MAX),
            None => Some(self.root.join(default)).filter(|p| p.is_file() && !p.is_symlink()),
        }
    }

    fn code(&mut self, m: &Manifest) {
        if let Some(main) = &m.main {
            self.html("main", main);
        }
        if m.contributes.is_empty() && m.main.is_none() {
            self.problem(
                "contributes",
                "is empty; only an extension with `main` may contribute nothing",
            );
        }
        for (i, permission) in m.permissions.iter().enumerate() {
            let field = format!("permissions[{i}]");
            if let Some(origin) = permission.strip_prefix(NETWORK_PERMISSION_PREFIX) {
                if !NETWORK_ORIGIN.is_match(origin) {
                    self.problem(
                        &field,
                        "network: takes * or one origin, like https://api.example.com",
                    );
                }
            } else if let Some(event) = permission.strip_prefix(HOOKS_PERMISSION_PREFIX) {
                if event != "*" && hook_event(event).is_none() {
                    self.problem(&field, format!("\"{event}\" isn't a hook event"));
                }
            } else if let Some(name) = permission.strip_prefix(ENV_PERMISSION_PREFIX) {
                if !ENV_NAME.is_match(name) {
                    self.problem(&field, format!("\"{name}\" isn't an environment variable"));
                } else if self.author != Author::Bundled && is_muon_key_name(name) {
                    self.problem(
                        &field,
                        format!(
                            "${name} holds one of Muon's provider keys, which extensions can't read"
                        ),
                    );
                }
            } else if !CODE_PERMISSIONS.contains(&permission.as_str()) {
                self.problem(&field, format!("\"{permission}\" isn't a permission"));
            }
        }
    }

    fn skills(&mut self, m: &Manifest) -> Vec<PackagedSkill> {
        let mut skills: Vec<PackagedSkill> = Vec::new();
        for (i, path) in m.contributes.skills.iter().enumerate() {
            let field = format!("contributes.skills[{i}]");
            let Some(dir) = self.dir(&field, path) else {
                continue;
            };
            let Some(skill_md) = self.file(&field, &format!("{path}/SKILL.md"), MAX_SKILL_BYTES)
            else {
                continue;
            };
            let Some(text) = self.text(&field, &skill_md) else {
                continue;
            };
            let front = skills::parse_skill_md(&text);
            let (Some(name), Some(description)) = (front.name, front.description) else {
                self.problem(
                    &field,
                    "SKILL.md needs a name and a description in its frontmatter",
                );
                continue;
            };
            if skills.iter().any(|s| s.name == name) {
                self.problem(&field, format!("another skill is also named \"{name}\""));
                continue;
            }
            skills.push(PackagedSkill {
                dir,
                name,
                description,
            });
        }
        skills
    }

    fn instructions(
        &mut self,
        m: &Manifest,
        own_settings: &HashSet<&str>,
    ) -> BTreeMap<String, String> {
        let mut texts = BTreeMap::new();
        for (i, decl) in m.contributes.instructions.iter().enumerate() {
            let field = format!("contributes.instructions[{i}]");
            self.local_id(&format!("{field}.id"), &decl.id);
            if texts.contains_key(&decl.id) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            if decl.roles.as_ref().is_some_and(Vec::is_empty) {
                self.problem(&format!("{field}.roles"), "list at least one role");
            }
            if let Some(when) = &decl.when
                && !own_settings.contains(when.setting.as_str())
            {
                self.problem(
                    &format!("{field}.when.setting"),
                    format!(
                        "\"{}\" isn't one of this extension's settings",
                        when.setting
                    ),
                );
            }
            let file = format!("{field}.file");
            if let Some(path) = self.file(&file, &decl.file, MAX_INSTRUCTION_BYTES)
                && let Some(text) = self.text(&file, &path)
            {
                texts.insert(decl.id.clone(), text);
            }
        }
        texts
    }

    fn writing_styles(&mut self, m: &Manifest) -> BTreeMap<String, String> {
        let mut texts = BTreeMap::new();
        for (i, decl) in m.contributes.writing_styles.iter().enumerate() {
            let field = format!("contributes.writingStyles[{i}]");
            self.local_id(&format!("{field}.id"), &decl.id);
            if texts.contains_key(&decl.id) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &decl.title);
            let file = format!("{field}.file");
            if let Some(path) = self.file(&file, &decl.file, MAX_STYLE_BYTES)
                && let Some(text) = self.text(&file, &path)
            {
                texts.insert(decl.id.clone(), text);
            }
        }
        texts
    }

    fn providers(&mut self, m: &Manifest, own: &HashSet<&str>) -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        for (i, path) in m.contributes.providers.iter().enumerate() {
            let field = format!("contributes.providers[{i}]");
            let Some(file) = self.file(&field, path, u64::MAX) else {
                continue;
            };
            let Some(text) = self.text(&field, &file) else {
                continue;
            };
            // The provider loader checks the definition itself, after the
            // variables are substituted; here it only has to be JSON.
            let definition = match serde_json::from_str::<Value>(&text) {
                Ok(definition) => definition,
                Err(e) => {
                    self.problem(&field, format!("isn't valid JSON: {e}"));
                    continue;
                }
            };
            self.variables(&field, &text, own);
            if definition
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.contains("${"))
            {
                self.problem(&format!("{field} id"), "can't use variables");
            }
            if let Some(name) = definition.pointer("/auth/env").and_then(Value::as_str) {
                self.env_read(&format!("{field} auth.env"), name);
            }
            files.push((file, text));
        }
        files
    }

    fn mcp_servers(&mut self, m: &Manifest, own: &HashSet<&str>) {
        for (name, server) in &m.contributes.mcp_servers {
            let field = format!("contributes.mcpServers.{name}");
            if !SERVER_NAME.is_match(name) {
                self.problem(
                    &field,
                    "the key may use letters, digits, '_' and '-', at most 32",
                );
            }
            match server.kind.as_deref() {
                Some("http") => {
                    if !server
                        .url
                        .as_deref()
                        .is_some_and(|u| u.starts_with("https://") || u.starts_with("http://"))
                    {
                        self.problem(
                            &format!("{field}.url"),
                            "an http server needs an http(s) URL",
                        );
                    }
                    let url = server.url.as_deref().unwrap_or_default();
                    let secrets = !server.headers.is_empty() || url.contains("${");
                    if let Some(problem) = insecure_http(url, secrets) {
                        self.problem(&format!("{field}.url"), problem);
                    }
                    if server.command.is_some()
                        || !server.args.is_empty()
                        || !server.env.is_empty()
                        || !server.requires.is_empty()
                    {
                        self.problem(
                            &field,
                            "an http server takes no command, args, env or requires",
                        );
                    }
                }
                None | Some("stdio") => {
                    if server
                        .command
                        .as_deref()
                        .is_none_or(|c| c.trim().is_empty())
                    {
                        self.problem(&format!("{field}.command"), "is required");
                    }
                    if server.url.is_some() || !server.headers.is_empty() {
                        self.problem(
                            &field,
                            "a command server takes no url or headers; set \"type\": \"http\"",
                        );
                    }
                }
                Some(other) => self.problem(
                    &format!("{field}.type"),
                    format!("\"{other}\" isn't stdio or http"),
                ),
            }
            if server
                .timeout_seconds
                .is_some_and(|t| !(1..=600).contains(&t))
            {
                self.problem(&format!("{field}.timeoutSeconds"), "must be 1 to 600");
            }
            if let Some(tool) = &server.unless_provider_tool {
                self.provider_tool_name(&format!("{field}.unlessProviderTool"), tool);
            }
            let strings = server
                .command
                .iter()
                .chain(&server.args)
                .chain(server.env.values())
                .chain(&server.url)
                .chain(server.headers.values());
            for text in strings {
                self.variables(&field, text, own);
            }
        }
    }

    fn provider_tools(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, decl) in m.contributes.provider_tools.iter().enumerate() {
            let field = format!("contributes.providerTools[{i}]");
            self.provider_tool_name(&field, decl.name());
            if !seen.insert(decl.name()) {
                self.problem(&field, format!("\"{}\" is listed twice", decl.name()));
            }
            let Some(options) = decl.options() else {
                continue;
            };
            let settings = [
                ("maxUses", &options.max_uses, SettingType::Integer),
                (
                    "allowedDomains",
                    &options.allowed_domains,
                    SettingType::StringList,
                ),
                (
                    "blockedDomains",
                    &options.blocked_domains,
                    SettingType::StringList,
                ),
            ];
            for (option, key, kind) in settings {
                let Some(key) = key else { continue };
                let own = m.contributes.settings.iter().find(|s| &s.key == key);
                if own.is_none_or(|s| s.kind != kind) {
                    let kind = match kind {
                        SettingType::Integer => "an integer",
                        _ => "a stringList",
                    };
                    self.problem(
                        &format!("{field}.{option}"),
                        format!("\"{key}\" must be {kind} setting this extension declares"),
                    );
                }
            }
        }
    }

    fn provider_tool_name(&mut self, field: &str, name: &str) {
        let names = crate::provider::SERVER_TOOL_NAMES;
        if !names.contains(&name) {
            let known = names.join(" or ");
            self.problem(
                field,
                format!("unknown provider tool \"{name}\"; use {known}"),
            );
        }
    }

    fn commands(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        let mut slashes = HashSet::new();
        for (i, command) in m.contributes.commands.iter().enumerate() {
            let field = format!("contributes.commands[{i}]");
            if !COMMAND_ID.is_match(&command.id) {
                self.problem(
                    &format!("{field}.id"),
                    "use letters and digits, starting with a letter",
                );
            } else if !seen.insert(command.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &command.title);
            self.lucide(&format!("{field}.icon"), command.icon.as_deref());
            let actions = [
                command.shell.is_some(),
                command.prompt.is_some(),
                command.panel.is_some(),
                command.code.is_some(),
            ];
            if actions.iter().filter(|set| **set).count() != 1 {
                self.problem(&field, "set exactly one of shell, prompt, panel and code");
            }
            if command.shell.is_none() && (command.cwd.is_some() || command.confirm.is_some()) {
                self.problem(&field, "cwd and confirm only apply to shell commands");
            }
            if command.prompt.is_none() && command.send.is_some() {
                self.problem(&field, "send only applies to prompt commands");
            }
            for (key, text) in [
                ("shell", &command.shell),
                ("prompt", &command.prompt),
                ("code", &command.code),
            ] {
                if text.as_deref().is_some_and(|t| t.trim().is_empty()) {
                    self.problem(&format!("{field}.{key}"), "must not be empty");
                }
            }
            if let Some(panel) = &command.panel
                && !m.contributes.panels.iter().any(|p| &p.id == panel)
            {
                self.problem(
                    &format!("{field}.panel"),
                    format!("there's no panel \"{panel}\""),
                );
            }
            if command.code.is_some() && m.main.is_none() {
                self.problem(&format!("{field}.code"), "code commands need `main`");
            }
            if let Some(shell) = &command.shell {
                self.shell_text(&format!("{field}.shell"), shell);
            }
            if let Some(when) = &command.when {
                self.when(&format!("{field}.when"), when);
            }
            if let Some(slash) = &command.slash {
                if command.prompt.is_none() {
                    self.problem(&format!("{field}.slash"), "only prompt commands go under /");
                } else if !is_slash_name(slash) {
                    self.problem(
                        &format!("{field}.slash"),
                        "use lowercase letters, digits and '-', at most 32, starting with a letter",
                    );
                } else if !slashes.insert(slash.as_str()) {
                    self.problem(&format!("{field}.slash"), "used twice");
                }
            }
        }
    }

    fn settings(&mut self, m: &Manifest) {
        let prefix = format!("{}.", camel_name(m.name()));
        let mut seen = HashSet::new();
        for (i, decl) in m.contributes.settings.iter().enumerate() {
            let field = format!("contributes.settings[{i}]");
            if !decl.key.starts_with(&prefix) || decl.key.len() == prefix.len() {
                self.problem(
                    &format!("{field}.key"),
                    format!("must start with \"{prefix}\""),
                );
            } else if (self.is_core_setting)(&decl.key) {
                self.problem(&format!("{field}.key"), "is a core setting");
            } else if !seen.insert(decl.key.as_str()) {
                self.problem(&format!("{field}.key"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &decl.title);
            match setting_kind(decl) {
                Ok(kind) => {
                    if let Err(why) = settings::check(&kind, &decl.default) {
                        self.problem(&format!("{field}.default"), why);
                    }
                }
                Err(why) => self.problem(&field, why),
            }
        }
    }

    fn themes(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, theme) in m.contributes.themes.iter().enumerate() {
            let field = format!("contributes.themes[{i}]");
            self.local_id(&format!("{field}.id"), &theme.id);
            if !seen.insert(theme.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            if theme.light.is_none() && theme.dark.is_none() {
                self.problem(&field, "needs a light or a dark variant");
            }
            for (variant, decl) in [("light", &theme.light), ("dark", &theme.dark)] {
                let Some(decl) = decl else { continue };
                for (token, color) in &decl.colors {
                    let at = format!("{field}.{variant}.colors.{token}");
                    if !is_color_token(token) {
                        self.problem(&at, "isn't a color token");
                    } else if !CSS_COLOR.is_match(color) {
                        self.problem(
                            &at,
                            format!("\"{color}\" isn't a color (use hex, rgb(), hsl() or oklch())"),
                        );
                    }
                }
                for (token, color) in &decl.editor {
                    let at = format!("{field}.{variant}.editor.{token}");
                    if !EDITOR_TOKENS.contains(&token.as_str()) {
                        self.problem(&at, "isn't an editor palette key");
                    } else if !HEX_COLOR.is_match(color) {
                        self.problem(&at, format!("\"{color}\" isn't a hex color"));
                    }
                }
            }
        }
    }

    fn editor_themes(&mut self, m: &Manifest) -> BTreeMap<String, EditorTheme> {
        let mut themes = BTreeMap::new();
        for (i, decl) in m.contributes.editor_themes.iter().enumerate() {
            let field = format!("contributes.editorThemes[{i}]");
            self.local_id(&format!("{field}.id"), &decl.id);
            if themes.contains_key(&decl.id) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &decl.title);
            let at = format!("{field}.path");
            let Some(path) = self.file(&at, &decl.path, MAX_EDITOR_THEME_BYTES) else {
                continue;
            };
            let Some(text) = self.text(&at, &path) else {
                continue;
            };
            match editor_themes::parse(&text, decl.appearance) {
                Ok(theme) => {
                    themes.insert(decl.id.clone(), theme);
                }
                Err(problems) => {
                    for problem in problems {
                        self.problem(&at, format!("{}: {problem}", decl.path));
                    }
                }
            }
        }
        themes
    }

    fn previews(&mut self, m: &Manifest) {
        let mut ids = HashSet::new();
        for (i, preview) in m.contributes.previews.iter().enumerate() {
            let field = format!("contributes.previews[{i}]");
            if preview.extensions.is_empty() {
                self.problem(&format!("{field}.extensions"), "list at least one");
            }
            for (j, suffix) in preview.extensions.iter().enumerate() {
                if !FILE_SUFFIX.is_match(suffix) {
                    self.problem(
                        &format!("{field}.extensions[{j}]"),
                        format!("\"{suffix}\" isn't a file extension"),
                    );
                }
            }
            match (&preview.renderer, &preview.entry) {
                (Some(renderer), None) => {
                    if preview.id.is_some() || preview.title.is_some() || preview.priority.is_some()
                    {
                        self.problem(&field, "a mapping takes only extensions, as and language");
                    }
                    if preview.language.is_some()
                        && *renderer != crate::protocol::BuiltinPreview::Code
                    {
                        self.problem(
                            &format!("{field}.language"),
                            "only applies to \"as\": \"code\"",
                        );
                    }
                    for suffix in &preview.extensions {
                        if BUILTIN_PREVIEW_EXTENSIONS
                            .contains(&suffix.to_ascii_lowercase().as_str())
                        {
                            self.problem(
                                &format!("{field}.extensions"),
                                format!(".{suffix} already has a built-in preview"),
                            );
                        }
                    }
                }
                (None, Some(entry)) => {
                    let (Some(id), Some(title)) = (&preview.id, &preview.title) else {
                        self.problem(&field, "a code preview needs an id and a title");
                        continue;
                    };
                    self.local_id(&format!("{field}.id"), id);
                    if !ids.insert(id.clone()) {
                        self.problem(&format!("{field}.id"), "used twice");
                    }
                    self.non_empty(&format!("{field}.title"), title);
                    if preview.language.is_some() {
                        self.problem(&format!("{field}.language"), "only applies to mappings");
                    }
                    self.html(&format!("{field}.entry"), entry);
                }
                _ => self.problem(
                    &field,
                    "set either \"as\" (a mapping) or \"entry\" (a code preview)",
                ),
            }
        }
    }

    fn presets(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, preset) in m.contributes.permission_presets.iter().enumerate() {
            let field = format!("contributes.permissionPresets[{i}]");
            self.local_id(&format!("{field}.id"), &preset.id);
            if !seen.insert(preset.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            if preset.commands.is_empty() {
                self.problem(&format!("{field}.commands"), "list at least one");
            }
            for (j, pattern) in preset.commands.iter().enumerate() {
                if !permissions::is_offerable_rule(pattern) {
                    self.problem(
                        &format!("{field}.commands[{j}]"),
                        format!("\"{pattern}\" is broader than Muon would ever suggest"),
                    );
                }
            }
            if let Some(detect) = &preset.detect
                && relative(&detect.file_exists).is_none()
            {
                self.problem(
                    &format!("{field}.detect.fileExists"),
                    "must be a relative path inside the project",
                );
            }
        }
    }

    fn layout_profiles(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, profile) in m.contributes.layout_profiles.iter().enumerate() {
            let field = format!("contributes.layoutProfiles[{i}]");
            self.local_id(&format!("{field}.id"), &profile.id);
            if !seen.insert(profile.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &profile.title);
            self.non_empty(&format!("{field}.description"), &profile.description);
            for (path, problem) in crate::layout::problems(&profile.spec) {
                self.problem(
                    format!("{field}.spec.{path}").trim_end_matches('.'),
                    problem,
                );
            }
            let files = profile.detect.iter().flat_map(|d| d.files.iter());
            for (j, file) in files.enumerate() {
                if relative(file).is_none() {
                    self.problem(
                        &format!("{field}.detect.files[{j}]"),
                        "must be a relative path inside the project",
                    );
                }
            }
        }
    }

    fn model_profiles(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, profile) in m.contributes.model_profiles.iter().enumerate() {
            let field = format!("contributes.modelProfiles[{i}]");
            self.local_id(&format!("{field}.id"), &profile.id);
            if !seen.insert(profile.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            for (inner, problem) in profile.problems() {
                self.problem(&format!("{field}.{inner}"), problem);
            }
        }
    }

    fn hooks(&mut self, m: &Manifest) {
        for (event, groups) in &m.contributes.hooks {
            for (i, group) in groups.iter().enumerate() {
                let field = format!("contributes.hooks.{event:?}[{i}]");
                if let Some(matcher) = group.matcher.as_deref().filter(|m| !m.is_empty())
                    && let Err(e) = Regex::new(matcher)
                {
                    self.problem(
                        &format!("{field}.matcher"),
                        format!("isn't a valid regex: {e}"),
                    );
                }
                if group.hooks.is_empty() {
                    self.problem(&format!("{field}.hooks"), "list at least one");
                }
                for (j, hook) in group.hooks.iter().enumerate() {
                    let at = format!("{field}.hooks[{j}]");
                    if hook.kind != "command" {
                        self.problem(&format!("{at}.type"), "must be \"command\"");
                    }
                    if hook.command.trim().is_empty() {
                        self.problem(&format!("{at}.command"), "must not be empty");
                    }
                    if hook
                        .timeout
                        .is_some_and(|t| !(1..=MAX_HOOK_TIMEOUT_SECONDS).contains(&t))
                    {
                        self.problem(&format!("{at}.timeout"), "must be 1 to 600 seconds");
                    }
                    self.shell_text(&format!("{at}.command"), &hook.command);
                    self.fail_closed(&at, *event, &hook.fail_closed);
                }
            }
        }
    }

    /// A guard's `failClosed`: `PreToolUse` only, with valid regexes.
    fn fail_closed(&mut self, at: &str, event: HookEvent, fields: &BTreeMap<String, Vec<String>>) {
        if fields.is_empty() {
            return;
        }
        let field = format!("{at}.failClosed");
        if event != HookEvent::PreToolUse {
            self.problem(&field, "only PreToolUse hooks can fail closed");
        }
        for (input, patterns) in fields {
            if patterns.is_empty() {
                self.problem(&format!("{field}.{input}"), "list at least one");
            }
            for (k, pattern) in patterns.iter().enumerate() {
                if let Err(e) = Regex::new(pattern) {
                    self.problem(
                        &format!("{field}.{input}[{k}]"),
                        format!("isn't a valid regex: {e}"),
                    );
                }
            }
        }
    }

    /// Composer actions, task-list actions, menus, thread marks and status items.
    fn chrome(&mut self, m: &Manifest) {
        let has_command = |id: &str| m.contributes.commands.iter().any(|c| c.id == id);
        for (i, action) in m.contributes.composer_actions.iter().enumerate() {
            let field = format!("contributes.composerActions[{i}]");
            if !has_command(&action.command) {
                self.problem(
                    &format!("{field}.command"),
                    format!("there's no command \"{}\"", action.command),
                );
            }
            self.lucide(&format!("{field}.icon"), action.icon.as_deref());
        }
        for (i, action) in m.contributes.task_list_actions.iter().enumerate() {
            let field = format!("contributes.taskListActions[{i}]");
            match m
                .contributes
                .commands
                .iter()
                .find(|c| c.id == action.command)
            {
                None => self.problem(
                    &format!("{field}.command"),
                    format!("there's no command \"{}\"", action.command),
                ),
                // It runs for one agent, which only panels and code commands receive.
                Some(c) if c.panel.is_none() && c.code.is_none() => self.problem(
                    &format!("{field}.command"),
                    "task list actions run `panel` or `code` commands",
                ),
                Some(_) => {}
            }
            if let Some(title) = &action.title {
                self.non_empty(&format!("{field}.title"), title);
            }
            self.lucide(&format!("{field}.icon"), action.icon.as_deref());
        }
        for (kind, items) in &m.contributes.menus {
            let field = format!("contributes.menus.{}", menu_name(*kind));
            if items.len() > MAX_MENU_ITEMS {
                self.problem(&field, format!("at most {MAX_MENU_ITEMS} items per menu"));
            }
            for (i, item) in items.iter().enumerate() {
                if !has_command(&item.command) {
                    self.problem(
                        &format!("{field}[{i}].command"),
                        format!("there's no command \"{}\"", item.command),
                    );
                }
                if let Some(when) = &item.when {
                    self.when(&format!("{field}[{i}].when"), when);
                }
            }
        }
        if m.contributes.thread_marks.len() > MAX_THREAD_MARKS {
            self.problem(
                "contributes.threadMarks",
                format!("at most {MAX_THREAD_MARKS}"),
            );
        }
        let mut marks = HashSet::new();
        for (i, mark) in m.contributes.thread_marks.iter().enumerate() {
            let field = format!("contributes.threadMarks[{i}]");
            self.local_id(&format!("{field}.id"), &mark.id);
            if !marks.insert(mark.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.lucide(&format!("{field}.icon"), Some(&mark.icon));
            let tooltip = mark.tooltip.trim();
            if tooltip.is_empty() || tooltip.chars().count() > MAX_TOOLTIP_CHARS {
                self.problem(
                    &format!("{field}.tooltip"),
                    format!("must be 1 to {MAX_TOOLTIP_CHARS} characters"),
                );
            }
        }
        let starts_main = m.main.is_some() && m.activation == Some(Activation::Startup);
        for (i, item) in m.contributes.status_items.iter().enumerate() {
            let field = format!("contributes.statusItems[{i}]");
            self.local_id(&format!("{field}.id"), &item.id);
            if !starts_main {
                self.problem(
                    &field,
                    "status items need `main` with \"activation\": \"startup\"",
                );
            }
            if let Some(command) = &item.command
                && !has_command(command)
            {
                self.problem(
                    &format!("{field}.command"),
                    format!("there's no command \"{command}\""),
                );
            }
        }
    }

    fn panels(&mut self, m: &Manifest) {
        let mut seen = HashSet::new();
        for (i, panel) in m.contributes.panels.iter().enumerate() {
            let field = format!("contributes.panels[{i}]");
            self.local_id(&format!("{field}.id"), &panel.id);
            if !seen.insert(panel.id.as_str()) {
                self.problem(&format!("{field}.id"), "used twice");
            }
            self.non_empty(&format!("{field}.title"), &panel.title);
            self.lucide(&format!("{field}.icon"), panel.icon.as_deref());
            self.html(&format!("{field}.entry"), &panel.entry);
        }
    }

    // ---- Small checks ----------------------------------------------------

    fn local_id(&mut self, field: &str, id: &str) {
        if !LOCAL_ID.is_match(id) {
            self.problem(
                field,
                format!("\"{id}\" must start with a letter and use letters, digits and '-'"),
            );
        }
    }

    fn when(&mut self, field: &str, text: &str) {
        if let Err(why) = when::check(text) {
            self.problem(field, why);
        }
    }

    fn non_empty(&mut self, field: &str, text: &str) {
        if text.trim().is_empty() {
            self.problem(field, "must not be empty");
        }
    }

    fn lucide(&mut self, field: &str, icon: Option<&str>) {
        if icon.is_some_and(|icon| !LUCIDE.is_match(icon)) {
            self.problem(field, "must be lucide:<name>");
        }
    }

    /// `${setting:…}` may only name the extension's own settings, and
    /// `${env:…}` only variables the manifest declares.
    fn variables(&mut self, field: &str, text: &str, own: &HashSet<&str>) {
        for key in subst::setting_references(text) {
            if !own.contains(key) {
                self.problem(
                    field,
                    format!("${{setting:{key}}} isn't one of this extension's settings"),
                );
            }
        }
        for name in subst::env_references(text) {
            self.env_read(field, name);
        }
    }

    /// Reading the environment variable `name` needs `env:<name>` in
    /// `permissions`, so consent shows it. Muon's own extensions and the
    /// servers the user added to `user.mcp` (checked when added) don't.
    fn env_read(&mut self, field: &str, name: &str) {
        if self.author == Author::Other && !self.env.contains(name) {
            self.problem(
                field,
                format!("reads ${name}; declare \"{ENV_PERMISSION_PREFIX}{name}\" in permissions"),
            );
        }
    }

    /// The variables external agents' URLs and credentials read.
    fn external_agents(&mut self, m: &Manifest, own: &HashSet<&str>) {
        for (i, agent) in m.contributes.external_agents.iter().enumerate() {
            let field = format!("contributes.externalAgents[{i}]");
            for url in agent.url.iter().chain(&agent.agent_card_url) {
                self.variables(&field, url, own);
            }
            let texts: Vec<&String> = match &agent.auth {
                Some(ExternalAuth::Env { var }) => {
                    self.env_read(&format!("{field}.auth.var"), var);
                    Vec::new()
                }
                Some(ExternalAuth::Bearer { token }) => token.iter().collect(),
                Some(ExternalAuth::Header { name, value }) => vec![name, value],
                Some(ExternalAuth::ApiKey { name, value, .. }) => {
                    std::iter::once(name).chain(value).collect()
                }
                Some(ExternalAuth::Basic { credentials }) => credentials.iter().collect(),
                Some(ExternalAuth::None) | None => Vec::new(),
            };
            for text in texts {
                self.variables(&format!("{field}.auth"), text, own);
            }
        }
    }

    /// Shell command lines are never substituted (a value would be parsed as
    /// shell syntax), so a `${…}` variable there is a mistake.
    fn shell_text(&mut self, field: &str, text: &str) {
        for (variable, instead) in subst::in_shell_text(text) {
            self.problem(
                field,
                format!("{variable} isn't substituted in shell commands; use {instead}"),
            );
        }
    }

    fn html(&mut self, field: &str, path: &str) {
        if !(path.ends_with(".html") || path.ends_with(".htm")) {
            self.problem(field, "must be an .html file");
        }
        self.file(field, path, u64::MAX);
    }

    fn text(&mut self, field: &str, path: &Path) -> Option<String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(e) => {
                self.problem(field, format!("can't read {}: {e}", path.display()));
                None
            }
        }
    }

    fn file(&mut self, field: &str, path: &str, max_bytes: u64) -> Option<PathBuf> {
        let full = self.inside(field, path)?;
        match std::fs::metadata(&full) {
            Ok(meta) if meta.is_file() && meta.len() <= max_bytes => Some(full),
            Ok(meta) if meta.is_file() => {
                self.problem(
                    field,
                    format!("{path} is larger than {} KB", max_bytes / 1024),
                );
                None
            }
            Ok(_) => {
                self.problem(field, format!("{path} isn't a file"));
                None
            }
            Err(_) => {
                self.problem(field, format!("{path} doesn't exist"));
                None
            }
        }
    }

    fn dir(&mut self, field: &str, path: &str) -> Option<PathBuf> {
        let full = self.inside(field, path)?;
        if full.is_dir() {
            Some(full)
        } else {
            self.problem(field, format!("{path} isn't a folder"));
            None
        }
    }

    /// `path` under the root, if it stays inside it and no part of it is a symlink.
    fn inside(&mut self, field: &str, path: &str) -> Option<PathBuf> {
        let Some(parts) = relative(path) else {
            self.problem(
                field,
                format!("\"{path}\" must be a relative path inside the extension"),
            );
            return None;
        };
        let mut full = self.root.to_path_buf();
        for part in parts {
            full.push(part);
            if full
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
            {
                self.problem(field, format!("{path} is a symlink"));
                return None;
            }
        }
        Some(full)
    }
}

/// The parts of a relative path that never leaves its root.
pub fn relative(path: &str) -> Option<Vec<&std::ffi::OsStr>> {
    if path.is_empty() || path.contains('\\') {
        return None;
    }
    let mut parts = Vec::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => parts.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then_some(parts)
}

fn is_color_token(token: &str) -> bool {
    COLOR_TOKENS.contains(&token)
        || token
            .strip_prefix("agent-")
            .is_some_and(|n| n.len() == 1 && ('0'..='7').contains(&n.chars().next().unwrap_or('x')))
}

/// A menu's key in `contributes.menus`.
fn menu_name(kind: MenuKind) -> &'static str {
    match kind {
        MenuKind::Thread => "thread",
        MenuKind::File => "file",
        MenuKind::Tab => "tab",
        MenuKind::Folder => "folder",
    }
}

fn hook_event(name: &str) -> Option<HookEvent> {
    serde_json::from_value(Value::String(name.to_owned())).ok()
}

/// Setting keys start with the extension's name in camelCase, as in VS
/// Code (`web-kit` → `webKit.`).
pub fn camel_name(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The settings registry's form of a declared setting.
pub fn setting_kind(decl: &SettingDecl) -> Result<SettingKind, String> {
    let range_applies = matches!(decl.kind, SettingType::Integer | SettingType::Number);
    if !range_applies && (decl.min.is_some() || decl.max.is_some()) {
        return Err("min and max only apply to integer and number settings".into());
    }
    if decl.kind != SettingType::String && decl.multiline.is_some() {
        return Err("multiline only applies to string settings".into());
    }
    if decl.kind != SettingType::Enum && decl.options.is_some() {
        return Err("options only apply to enum settings".into());
    }
    let whole = |n: Option<f64>| match n {
        Some(n) if n.fract() != 0.0 => {
            Err("min and max of an integer setting must be whole numbers".to_owned())
        }
        n => Ok(n.map(|n| n as i64)),
    };
    Ok(match decl.kind {
        SettingType::Boolean => SettingKind::Boolean,
        SettingType::Integer => SettingKind::Integer {
            min: whole(decl.min)?,
            max: whole(decl.max)?,
        },
        SettingType::Number => SettingKind::Number {
            min: decl.min,
            max: decl.max,
        },
        SettingType::String => SettingKind::String {
            multiline: decl.multiline.unwrap_or(false),
        },
        SettingType::StringList => SettingKind::StringList,
        SettingType::Enum => {
            let options = decl.options.as_deref().unwrap_or_default();
            if options.is_empty() {
                return Err("an enum setting needs options".into());
            }
            let mut seen = HashSet::new();
            if let Some(dup) = options.iter().find(|o| !seen.insert(o.value.as_str())) {
                return Err(format!("the option \"{}\" is listed twice", dup.value));
            }
            SettingKind::Enum {
                options: options
                    .iter()
                    .map(|o| EnumOption {
                        value: o.value.clone(),
                        label: o.label.clone(),
                        description: o.description.clone().unwrap_or_default(),
                    })
                    .collect(),
                open: false,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one core setting these tests use.
    fn core_setting(key: &str) -> bool {
        key == "agent.defaultMode"
    }
    use serde_json::json;

    /// A change to the base manifest or its folder.
    type Change = Box<dyn FnOnce(&mut Value, &Path)>;

    /// A valid extension touching most contribution points.
    fn base() -> Value {
        json!({
            "manifestVersion": 1, "id": "acme.web-kit", "version": "1.0.0",
            "engines": { "muon": ">=0.1.0" }, "displayName": "Web kit",
            "description": "Skills and commands for web work.", "categories": ["skills"],
            "contributes": {
                "skills": ["skills/review"],
                "instructions": [{ "id": "a11y", "file": "a11y.md", "when": { "setting": "webKit.notes" } }],
                "writingStyles": [{ "id": "terse", "title": "Terse", "description": "Short.", "file": "terse.md" }],
                "settings": [{ "key": "webKit.notes", "title": "Notes", "description": "", "type": "boolean", "default": true }],
                "commands": [{ "id": "review", "title": "Review", "prompt": "Review this branch.",
                               "when": "thread.hasBranch", "slash": "review" }],
                "composerActions": [{ "command": "review" }],
                "menus": { "thread": [{ "command": "review", "when": "!thread.archived" }] },
                "threadMarks": [{ "id": "reviewed", "icon": "lucide:check", "tooltip": "Reviewed" }],
                "previews": [{ "extensions": ["mdc"], "as": "markdown" }],
                "permissionPresets": [{ "id": "pnpm", "title": "pnpm", "description": "", "commands": ["pnpm test *"] }],
                "layoutProfiles": [{ "id": "site", "title": "Site", "description": "Browser beside the thread.",
                    "spec": { "main": { "split": "row", "children": [{ "panels": ["thread"] }, { "panels": [{ "browser": "http://localhost:3000" }] }] } },
                    "detect": { "files": ["vite.config.ts"] } }],
                "modelProfiles": [{ "id": "mixed", "title": "Mixed", "tiers": { "standard": "anthropic:claude-sonnet-*", "fast": ["gemini:gemini-*-flash-lite*"] } }],
                "hooks": { "PreToolUse": [{ "matcher": "bash", "hooks": [{ "type": "command", "command": "./guard.sh" }] }] },
                "mcpServers": { "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] } },
                "themes": [{ "id": "paper", "title": "Paper", "light": { "colors": { "background": "#fffdf7" } } }]
            }
        })
    }

    fn folder(manifest: &Value) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("skills/review")).unwrap();
        std::fs::write(
            root.join("skills/review/SKILL.md"),
            "---\nname: review\ndescription: Review code\n---\nSteps.\n",
        )
        .unwrap();
        std::fs::write(root.join("a11y.md"), "Check focus and labels.").unwrap();
        std::fs::write(root.join("terse.md"), "Be terse.").unwrap();
        std::fs::write(root.join(manifest::FILE_NAME), manifest.to_string()).unwrap();
        dir
    }

    fn problems(change: impl FnOnce(&mut Value, &Path)) -> Vec<String> {
        let dir = folder(&base());
        let mut manifest = base();
        change(&mut manifest, dir.path());
        std::fs::write(dir.path().join(manifest::FILE_NAME), manifest.to_string()).unwrap();
        match load(dir.path(), Author::Other, core_setting) {
            Ok(_) => Vec::new(),
            Err(failure) => failure.problems,
        }
    }

    #[test]
    fn the_base_extension_is_valid() {
        let dir = folder(&base());
        let package = load(dir.path(), Author::Other, core_setting)
            .unwrap_or_else(|f| panic!("{:?}", f.problems));
        assert_eq!(package.skills[0].name, "review");
        assert_eq!(package.instructions["a11y"], "Check focus and labels.");
        assert!(package.incompatible.is_none());
    }

    #[test]
    fn declared_variables_and_local_http_are_fine() {
        let mut manifest = base();
        manifest["permissions"] = json!(["env:GITHUB_TOKEN"]);
        manifest["contributes"]["mcpServers"]["gh"] =
            json!({ "command": "x", "env": { "T": "${env:GITHUB_TOKEN}" } });
        manifest["contributes"]["mcpServers"]["local"] = json!({ "type": "http", "url": "http://127.0.0.1:8080/mcp", "headers": { "X-Key": "k" } });
        manifest["contributes"]["mcpServers"]["open"] =
            json!({ "type": "http", "url": "http://mcp.acme.dev" });
        let dir = folder(&manifest);
        load(dir.path(), Author::Other, core_setting)
            .unwrap_or_else(|f| panic!("{:?}", f.problems));
        // Muon checks the user's own servers when they're added.
        manifest["id"] = json!("user.mcp");
        manifest["permissions"] = json!([]);
        manifest["contributes"] =
            json!({ "mcpServers": { "gh": manifest["contributes"]["mcpServers"]["gh"] } });
        let dir = folder(&manifest);
        load(dir.path(), Author::Muon, core_setting).unwrap_or_else(|f| panic!("{:?}", f.problems));
    }

    #[test]
    fn an_unsupported_muon_version_is_incompatible_not_invalid() {
        let mut manifest = base();
        manifest["engines"]["muon"] = json!(">=0.2.0 <0.4.0 || ^9");
        let dir = folder(&manifest);
        let package = load(dir.path(), Author::Other, core_setting).unwrap();
        assert!(package.incompatible.unwrap().contains(">=0.2.0"));
        manifest["engines"]["muon"] = json!(">=0.1.0 <0.4.0");
        std::fs::write(dir.path().join(manifest::FILE_NAME), manifest.to_string()).unwrap();
        assert!(
            load(dir.path(), Author::Other, core_setting)
                .unwrap()
                .incompatible
                .is_none()
        );
    }

    #[test]
    fn every_rule_has_a_failing_case() {
        // Sets (or adds) the value at a JSON pointer.
        let set = |pointer: &'static str, value: Value| -> Change {
            Box::new(move |m: &mut Value, _: &Path| {
                let (parent, key) = pointer.rsplit_once('/').unwrap();
                match m.pointer_mut(parent).unwrap() {
                    Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
                    object => {
                        object[key] = value;
                    }
                }
            })
        };
        let cases: Vec<(&str, Change, &str)> = vec![
            (
                "manifest version",
                set("/manifestVersion", json!(2)),
                "manifestVersion",
            ),
            ("uppercase id", set("/id", json!("Acme.kit")), "id:"),
            (
                "reserved publisher",
                set("/id", json!("muon.kit")),
                "reserved",
            ),
            (
                "short version",
                set("/version", json!("1.0")),
                "isn't semver",
            ),
            (
                "build metadata",
                set("/version", json!("1.0.0+abc")),
                "build metadata",
            ),
            (
                "bad range",
                set("/engines/muon", json!("soon")),
                "engines.muon",
            ),
            (
                "long name",
                set("/displayName", json!("x".repeat(41))),
                "displayName",
            ),
            (
                "empty description",
                set("/description", json!("")),
                "description",
            ),
            (
                "bad lucide icon",
                set("/icon", json!("lucide:Bad Icon")),
                "icon",
            ),
            (
                "missing icon file",
                set("/icon", json!("icon.svg")),
                "doesn't exist",
            ),
            ("no categories", set("/categories", json!([])), "categories"),
            (
                "unknown category",
                set("/categories", json!(["games"])),
                "categories[0]",
            ),
            (
                "too many keywords",
                set(
                    "/keywords",
                    json!(["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"]),
                ),
                "keywords",
            ),
            (
                "bad keyword",
                set("/keywords", json!(["Bad"])),
                "keywords[0]",
            ),
            (
                "http repository",
                set("/repository", json!("http://example.com")),
                "repository",
            ),
            (
                "unknown key",
                Box::new(|m: &mut Value, _: &Path| {
                    m["colour"] = json!("red");
                }),
                "unknown field",
            ),
            (
                "nothing contributed",
                set("/contributes", json!({})),
                "contributes: is empty",
            ),
            (
                "unknown permission",
                set("/permissions", json!(["root"])),
                "permissions[0]",
            ),
            (
                "bad network origin",
                set("/permissions", json!(["network:ftp://x.dev"])),
                "permissions[0]",
            ),
            (
                "bad hook permission",
                set("/permissions", json!(["hooks:OnSave"])),
                "isn't a hook event",
            ),
            (
                "main isn't html",
                Box::new(|m: &mut Value, root: &Path| {
                    std::fs::write(root.join("bg.js"), "").unwrap();
                    m["main"] = json!("bg.js");
                }),
                "main",
            ),
            (
                "escaping path",
                set("/contributes/skills", json!(["../outside"])),
                "relative path",
            ),
            (
                "skill without description",
                Box::new(|_: &mut Value, root: &Path| {
                    std::fs::write(
                        root.join("skills/review/SKILL.md"),
                        "---\nname: review\n---\n",
                    )
                    .unwrap();
                }),
                "frontmatter",
            ),
            (
                "huge skill",
                Box::new(|_: &mut Value, root: &Path| {
                    std::fs::write(root.join("skills/review/SKILL.md"), "x".repeat(65 * 1024))
                        .unwrap();
                }),
                "larger than 64 KB",
            ),
            (
                "huge instruction",
                Box::new(|_: &mut Value, root: &Path| {
                    std::fs::write(root.join("a11y.md"), "x".repeat(9 * 1024)).unwrap();
                }),
                "larger than 8 KB",
            ),
            (
                "foreign when setting",
                set(
                    "/contributes/instructions/0/when/setting",
                    json!("other.flag"),
                ),
                "when.setting",
            ),
            (
                "duplicate style",
                Box::new(|m: &mut Value, _: &Path| {
                    let style = m["contributes"]["writingStyles"][0].clone();
                    m["contributes"]["writingStyles"]
                        .as_array_mut()
                        .unwrap()
                        .push(style);
                }),
                "used twice",
            ),
            (
                "unprefixed setting",
                set("/contributes/settings/0/key", json!("other.notes")),
                "must start with \"webKit.\"",
            ),
            (
                "core setting",
                Box::new(|m: &mut Value, _: &Path| {
                    m["id"] = json!("acme.agent");
                    m["contributes"]["settings"][0]["key"] = json!("agent.defaultMode");
                    m["contributes"]["instructions"][0]["when"]["setting"] =
                        json!("agent.defaultMode");
                }),
                "is a core setting",
            ),
            (
                "wrong default",
                set("/contributes/settings/0/default", json!("yes")),
                "default",
            ),
            (
                "enum without options",
                set("/contributes/settings/0/type", json!("enum")),
                "needs options",
            ),
            (
                "two actions",
                set("/contributes/commands/0/shell", json!("pnpm i")),
                "exactly one",
            ),
            (
                "missing panel",
                Box::new(|m: &mut Value, _: &Path| {
                    m["contributes"]["commands"][0] =
                        json!({ "id": "review", "title": "Review", "panel": "meter" });
                }),
                "no panel",
            ),
            (
                "bad command id",
                set("/contributes/commands/0/id", json!("1st")),
                "commands[0].id",
            ),
            (
                "unknown composer command",
                set("/contributes/composerActions/0/command", json!("nope")),
                "no command",
            ),
            (
                "unknown task list command",
                set(
                    "/contributes/taskListActions",
                    json!([{ "command": "nope" }]),
                ),
                "taskListActions[0].command: there's no command",
            ),
            (
                "task list action running a prompt",
                set(
                    "/contributes/taskListActions",
                    json!([{ "command": "review" }]),
                ),
                "run `panel` or `code` commands",
            ),
            (
                "status item without main",
                set(
                    "/contributes/statusItems",
                    json!([{ "id": "size", "tooltip": "Size" }]),
                ),
                "status items need",
            ),
            (
                "css injection",
                set(
                    "/contributes/themes/0/light/colors/background",
                    json!("red; x: y"),
                ),
                "isn't a color",
            ),
            (
                "unknown token",
                set("/contributes/themes/0/light/colors/glow", json!("#fff")),
                "isn't a color token",
            ),
            (
                "theme without variants",
                set(
                    "/contributes/themes/0",
                    json!({ "id": "paper", "title": "Paper" }),
                ),
                "light or a dark",
            ),
            (
                "editor theme outside the extension",
                editor_theme("../dusk.json", "dark", None),
                "must be a relative path inside the extension",
            ),
            (
                "editor theme too large",
                editor_theme(
                    "big.json",
                    "dark",
                    Some(format!(
                        r#"{{ "base": "vs-dark", "rules": [], "pad": "{}" }}"#,
                        "x".repeat(MAX_EDITOR_THEME_BYTES as usize)
                    )),
                ),
                "is larger than 512 KB",
            ),
            (
                "editor theme color",
                editor_theme(
                    "dusk.json",
                    "dark",
                    Some(
                        r##"{ "base": "vs-dark", "colors": { "editor.background": "teal" } }"##
                            .into(),
                    ),
                ),
                "contributes.editorThemes[0].path: dusk.json: colors.editor.background: \"teal\" isn't a hex color",
            ),
            (
                "editor theme appearance",
                editor_theme(
                    "dusk.json",
                    "light",
                    Some(r#"{ "base": "vs-dark" }"#.into()),
                ),
                "the file is a dark theme, but the manifest says \"light\"",
            ),
            (
                "editor theme isn't json",
                editor_theme("dusk.json", "dark", Some("{ \"base\": ".into())),
                "isn't valid JSON",
            ),
            (
                "built-in preview",
                set("/contributes/previews/0/extensions", json!(["md"])),
                "built-in preview",
            ),
            (
                "mapping and entry",
                set("/contributes/previews/0/entry", json!("x.html")),
                "either",
            ),
            (
                "broad preset",
                set(
                    "/contributes/permissionPresets/0/commands/0",
                    json!("bash *"),
                ),
                "broader",
            ),
            (
                "threads outside the sidebar",
                set(
                    "/contributes/layoutProfiles/0/spec/main/children/1/panels/0",
                    json!("threads"),
                ),
                "layoutProfiles[0].spec.main.children[1].panels[0]: Threads always stays in the sidebar",
            ),
            (
                "layout size",
                set(
                    "/contributes/layoutProfiles/0/spec/main/children/0/size",
                    json!(1.5),
                ),
                "layoutProfiles[0].spec.main.children[0].size: must be a fraction between 0 and 1",
            ),
            (
                "layout detect outside the project",
                set(
                    "/contributes/layoutProfiles/0/detect/files/0",
                    json!("../site/vite.config.ts"),
                ),
                "layoutProfiles[0].detect.files[0]: must be a relative path inside the project",
            ),
            (
                "layout profile without a description",
                set("/contributes/layoutProfiles/0/description", json!(" ")),
                "layoutProfiles[0].description: must not be empty",
            ),
            (
                "layout key misspelled",
                set("/contributes/layoutProfiles/0/spec/mian", json!({})),
                "mian",
            ),
            (
                "model profile without a provider",
                set(
                    "/contributes/modelProfiles/0/tiers/fast/0",
                    json!("gemini-flash"),
                ),
                "modelProfiles[0].tiers.fast[0]: \"gemini-flash\" must be <providerId>:<model glob>",
            ),
            (
                "model profile with a bad glob",
                set(
                    "/contributes/modelProfiles/0/tiers/standard",
                    json!("anthropic:["),
                ),
                "modelProfiles[0].tiers.standard[0]:",
            ),
            (
                "model profile naming no model",
                set("/contributes/modelProfiles/0/tiers", json!({})),
                "modelProfiles[0].tiers: name a model for at least one tier",
            ),
            (
                "model profile id",
                set("/contributes/modelProfiles/0/id", json!("Mixed Up")),
                "modelProfiles[0].id:",
            ),
            (
                "model profile twice",
                Box::new(|m: &mut Value, _: &Path| {
                    let first = m["contributes"]["modelProfiles"][0].clone();
                    m["contributes"]["modelProfiles"] = json!([first.clone(), first]);
                }),
                "modelProfiles[1].id: used twice",
            ),
            (
                "bad matcher",
                set("/contributes/hooks/PreToolUse/0/matcher", json!("(")),
                "regex",
            ),
            (
                "prompt hook",
                set(
                    "/contributes/hooks/PreToolUse/0/hooks/0/type",
                    json!("prompt"),
                ),
                "must be \"command\"",
            ),
            (
                "server without command",
                set("/contributes/mcpServers/fetch", json!({ "args": [] })),
                "command: is required",
            ),
            (
                "http server with command",
                set(
                    "/contributes/mcpServers/fetch",
                    json!({ "type": "http", "url": "https://x.dev", "command": "x" }),
                ),
                "takes no command",
            ),
            (
                "foreign variable",
                set(
                    "/contributes/mcpServers/fetch/args/0",
                    json!("${setting:other.key}"),
                ),
                "isn't one of this extension's settings",
            ),
            (
                "undeclared env variable",
                set(
                    "/contributes/mcpServers/fetch/args/0",
                    json!("--token=${env:GITHUB_TOKEN}"),
                ),
                "reads $GITHUB_TOKEN; declare \"env:GITHUB_TOKEN\" in permissions",
            ),
            (
                "env permission for a provider key",
                set("/permissions", json!(["env:ANTHROPIC_API_KEY"])),
                "$ANTHROPIC_API_KEY holds one of Muon's provider keys",
            ),
            (
                "env permission for an AWS credential",
                set("/permissions", json!(["env:AWS_SECRET_ACCESS_KEY"])),
                "provider keys",
            ),
            (
                "bad env permission",
                set("/permissions", json!(["env:NOT-A-NAME"])),
                "isn't an environment variable",
            ),
            (
                "undeclared provider auth variable",
                Box::new(|m: &mut Value, root: &Path| {
                    std::fs::write(
                        root.join("p.json"),
                        r#"{ "id": "p", "auth": { "env": "P_KEY" } }"#,
                    )
                    .unwrap();
                    m["contributes"]["providers"] = json!(["p.json"]);
                }),
                "auth.env: reads $P_KEY",
            ),
            (
                "provider id from a variable",
                Box::new(|m: &mut Value, root: &Path| {
                    std::fs::write(
                        root.join("p.json"),
                        r#"{ "id": "${setting:webKit.notes}" }"#,
                    )
                    .unwrap();
                    m["contributes"]["providers"] = json!(["p.json"]);
                }),
                "id: can't use variables",
            ),
            (
                "undeclared external agent variable",
                set(
                    "/contributes/externalAgents",
                    json!([{ "id": "a", "name": "A", "protocol": "a2a", "url": "https://a.dev",
                             "auth": { "type": "env", "var": "A_TOKEN" } }]),
                ),
                "externalAgents[0].auth.var: reads $A_TOKEN",
            ),
            (
                "credentials over plain http",
                set(
                    "/contributes/mcpServers/fetch",
                    json!({ "type": "http", "url": "http://mcp.acme.dev", "headers": { "X-Key": "k" } }),
                ),
                "needs https",
            ),
            (
                "the id Muon keeps for the user's servers",
                set("/id", json!("user.mcp")),
                "user.mcp is kept by Muon",
            ),
            (
                "unknown provider tool",
                set("/contributes/providerTools", json!(["webSerach"])),
                "unknown provider tool \"webSerach\"",
            ),
            (
                "provider tool twice",
                set(
                    "/contributes/providerTools",
                    json!(["webSearch", "webSearch"]),
                ),
                "listed twice",
            ),
            (
                "provider tool option from a setting of the wrong type",
                set(
                    "/contributes/providerTools",
                    json!([{ "name": "webSearch", "maxUses": "webKit.notes" }]),
                ),
                "providerTools[0].maxUses: \"webKit.notes\" must be an integer setting",
            ),
            (
                "mcp server unless an unknown provider tool",
                set(
                    "/contributes/mcpServers/fetch/unlessProviderTool",
                    json!("fetching"),
                ),
                "mcpServers.fetch.unlessProviderTool: unknown provider tool",
            ),
            (
                "when clause that isn't one",
                set("/contributes/commands/0/when", json!("window.top")),
                "commands[0].when: \"window.top\" isn't a when clause",
            ),
            (
                "slash on a command that isn't a prompt",
                Box::new(|m: &mut Value, _: &Path| {
                    m["contributes"]["commands"].as_array_mut().unwrap().push(
                        json!({ "id": "build", "title": "Build", "shell": "make", "slash": "build" }),
                    );
                }),
                "commands[1].slash: only prompt commands go under /",
            ),
            (
                "slash name",
                set("/contributes/commands/0/slash", json!("Review Now")),
                "commands[0].slash: use lowercase letters",
            ),
            (
                "slash name twice",
                Box::new(|m: &mut Value, _: &Path| {
                    m["contributes"]["commands"].as_array_mut().unwrap().push(
                        json!({ "id": "again", "title": "Again", "prompt": "Again.", "slash": "review" }),
                    );
                }),
                "commands[1].slash: used twice",
            ),
            (
                "menu item for no command",
                set("/contributes/menus/thread/0/command", json!("nope")),
                "menus.thread[0].command: there's no command \"nope\"",
            ),
            (
                "menu item with a bad when",
                set(
                    "/contributes/menus/thread/0/when",
                    json!("thread.status == 'idle'"),
                ),
                "menus.thread[0].when:",
            ),
            (
                "menu Muon doesn't have",
                set("/contributes/menus", json!({ "sidebar": [] })),
                "unknown variant `sidebar`",
            ),
            (
                "too many menu items",
                set(
                    "/contributes/menus/file",
                    json!([{ "command": "review" }, { "command": "review" }, { "command": "review" },
                           { "command": "review" }, { "command": "review" }]),
                ),
                "menus.file: at most 4 items per menu",
            ),
            (
                "thread mark icon",
                set("/contributes/threadMarks/0/icon", json!("pr.svg")),
                "threadMarks[0].icon: must be lucide:<name>",
            ),
            (
                "thread mark twice",
                Box::new(|m: &mut Value, _: &Path| {
                    let mark = m["contributes"]["threadMarks"][0].clone();
                    m["contributes"]["threadMarks"] = json!([mark.clone(), mark]);
                }),
                "threadMarks[1].id: used twice",
            ),
            (
                "thread mark tooltip",
                set("/contributes/threadMarks/0/tooltip", json!(" ")),
                "threadMarks[0].tooltip: must be 1 to 80 characters",
            ),
            (
                "permission Muon doesn't have",
                set("/permissions", json!(["threads:delete"])),
                "\"threads:delete\" isn't a permission",
            ),
            (
                "provider isn't json",
                Box::new(|m: &mut Value, root: &Path| {
                    std::fs::write(root.join("p.json"), "{").unwrap();
                    m["contributes"]["providers"] = json!(["p.json"]);
                }),
                "valid JSON",
            ),
        ];
        let mut failed = Vec::new();
        for (name, change, expected) in cases {
            let found = problems(change);
            if !found.iter().any(|p| p.contains(expected)) {
                failed.push(format!("{name}: wanted {expected:?}, got {found:?}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// Adds one editor theme at `path`, writing `text` there when given.
    fn editor_theme(path: &'static str, appearance: &'static str, text: Option<String>) -> Change {
        Box::new(move |m: &mut Value, root: &Path| {
            if let Some(text) = text {
                std::fs::write(root.join(path), text).unwrap();
            }
            m["contributes"]["editorThemes"] = json!([
                { "id": "dusk", "title": "Dusk", "appearance": appearance, "path": path }
            ]);
        })
    }

    #[test]
    fn editor_themes_load_in_either_format() {
        let mut manifest = base();
        manifest["contributes"]["editorThemes"] = json!([
            { "id": "dusk", "title": "Dusk", "appearance": "dark", "path": "themes/dusk.json" },
            { "id": "meadow", "title": "Meadow", "appearance": "light", "path": "themes/meadow.json" }
        ]);
        let dir = folder(&manifest);
        std::fs::create_dir_all(dir.path().join("themes")).unwrap();
        std::fs::write(
            dir.path().join("themes/dusk.json"),
            r##"{ "base": "vs-dark", "inherit": true,
                 "rules": [{ "token": "keyword", "foreground": "c792ea" }],
                 "colors": { "editor.background": "#1b1d23" } }"##,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("themes/meadow.json"),
            r##"{
                // VS Code themes are often JSONC.
                "name": "Meadow", "type": "light",
                "colors": { "editor.background": "#fbfaf5", },
                "tokenColors": [{ "scope": "comment", "settings": { "foreground": "#8a8" } }],
            }"##,
        )
        .unwrap();
        let package = load(dir.path(), Author::Other, core_setting)
            .unwrap_or_else(|f| panic!("{:?}", f.problems));
        assert_eq!(
            package.editor_themes["dusk"].format,
            crate::protocol::EditorThemeFormat::Monaco
        );
        let meadow = &package.editor_themes["meadow"];
        assert_eq!(meadow.format, crate::protocol::EditorThemeFormat::Vscode);
        assert_eq!(meadow.theme["colors"]["editor.background"], "#fbfaf5");
        assert!(meadow.theme.get("name").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_files_are_refused() {
        let dir = folder(&base());
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.md"), "x").unwrap();
        std::fs::remove_file(dir.path().join("a11y.md")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.md"), dir.path().join("a11y.md"))
            .unwrap();
        let failure = load(dir.path(), Author::Other, core_setting).unwrap_err();
        assert!(
            failure.problems.iter().any(|p| p.contains("symlink")),
            "{:?}",
            failure.problems
        );
    }

    #[test]
    fn panels_ask_for_the_sidebar_the_bottom_or_the_center() {
        let with_placement = |placement: Value| {
            problems(move |m: &mut Value, root: &Path| {
                std::fs::write(root.join("board.html"), "<p>Board</p>").unwrap();
                m["contributes"]["panels"] = json!([{ "id": "board", "title": "Board",
                    "entry": "board.html", "scope": "thread", "placement": placement }]);
            })
        };
        for placement in ["sidebar", "bottom", "center"] {
            assert_eq!(
                with_placement(json!(placement)),
                Vec::<String>::new(),
                "{placement}"
            );
        }
        let top = with_placement(json!("top"));
        assert!(
            top.iter().any(|p| p.contains("unknown variant `top`")),
            "{top:?}"
        );
    }

    /// The schema and the manifest types list the same contribution points.
    #[test]
    fn the_schema_lists_every_contribution_point() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/schemas/muon-extension.schema.json");
        let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut in_schema: Vec<&str> = schema["$defs"]["contributes"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        // Meeting a field it doesn't know, serde names every one it does.
        let error = serde_json::from_value::<manifest::Contributes>(json!({ "?": 1 }))
            .unwrap_err()
            .to_string();
        let expected = error.split_once("expected one of").unwrap().1;
        let mut in_rust: Vec<&str> = expected
            .split(',')
            .map(|field| field.trim().trim_matches('`'))
            .collect();
        in_schema.sort_unstable();
        in_rust.sort_unstable();
        assert_eq!(in_schema, in_rust);
    }

    #[test]
    fn the_bundled_extensions_are_valid() {
        let bundled =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions");
        let mut ids = Vec::new();
        for entry in std::fs::read_dir(bundled).unwrap() {
            let dir = entry.unwrap().path();
            let package = load(&dir, Author::Bundled, core_setting)
                .unwrap_or_else(|f| panic!("{}: {:?}", dir.display(), f.problems));
            // The extension page shows the README as its overview.
            assert!(
                package.readme.is_some(),
                "{} has no README.md",
                dir.display()
            );
            ids.push(package.manifest.id);
        }
        for id in [
            "muon.building",
            "muon.cost-guard",
            "muon.guardrails",
            "muon.layouts",
            "muon.pr-helper",
            "muon.providers",
            "muon.runners",
            "muon.sharing",
            "muon.stack-presets",
            "muon.themes",
            "muon.ticket-board",
            "muon.web-research",
        ] {
            assert!(ids.iter().any(|i| i == id), "{id} in {ids:?}");
        }
    }
}
