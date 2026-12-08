//! User preferences, stored in `~/.muon/settings.json` like VS Code's settings.
//!
//! Every setting is declared once, in [`specs`]. The UI renders its settings
//! page from these declarations, and the engine reads effective values
//! through [`Prefs`]. A wrong or unknown entry in the file is reported and
//! ignored rather than breaking anything.

use serde_json::{Map, Value, json};

use crate::extensions::settings::check;
use crate::managed::Managed;
use crate::protocol::{AppliesTo, EnumOption, MarketplaceSource, SettingKind, SettingSpec};
use crate::provider::ModelProfile;

/// `agent.modelProfile`'s default: tiers come from the thread's own provider.
pub const THREAD_PROFILE: &str = "thread";

/// The prefix of the user's own model profiles' ids (`user/<id>`), from
/// `agent.modelProfiles`. Extension profiles are `<extensionId>/<id>`.
pub const USER_PROFILE_PREFIX: &str = "user/";

/// The bundled `muon.building` extension's plain style.
pub const DEFAULT_WRITING_STYLE: &str = "muon.building/plain";

/// The default marketplace sources: none in release builds until the
/// public, https host is decided (docs/marketplace-protocol.md §8), so a
/// real install never fetches packages over plain HTTP by default.
///
/// Dev builds (`debug_assertions`) get the local development servers: the
/// local marketplace (tools/marketplace, `pnpm marketplace`), and off by
/// default the static mock (tools/mock-marketplace), kept for testing a
/// second source and faults. A release build can still add them by hand.
pub fn default_marketplaces() -> Vec<MarketplaceSource> {
    if cfg!(debug_assertions) {
        dev_marketplaces()
    } else {
        Vec::new()
    }
}

/// The local development marketplaces, the defaults of dev builds.
pub fn dev_marketplaces() -> Vec<MarketplaceSource> {
    let source = |id: &str, name: &str, url: &str, enabled| MarketplaceSource {
        id: id.into(),
        name: name.into(),
        url: url.into(),
        enabled,
    };
    vec![
        source(
            "muon",
            "Muon Marketplace (local)",
            "http://127.0.0.1:7338/v1",
            true,
        ),
        source(
            "muon-mock",
            "Muon mock marketplace",
            "http://127.0.0.1:7337/v1",
            false,
        ),
    ]
}

/// Setting keys used in code. The UI reads its own keys from the specs.
pub mod keys {
    pub const DEFAULT_MODEL: &str = "agent.defaultModel";
    pub const DEFAULT_EFFORT: &str = "agent.defaultEffort";
    pub const DEFAULT_MODE: &str = "agent.defaultMode";
    pub const VISUAL_PROGRESS: &str = "agent.visualProgress";
    pub const SMART_MODELS: &str = "agent.smartModels";
    pub const MODEL_PROFILE: &str = "agent.modelProfile";
    pub const MODEL_PROFILES: &str = "agent.modelProfiles";
    pub const EFFICIENT_READS: &str = "agent.efficientReads";
    pub const SHOW_REASONING: &str = "agent.showReasoning";
    pub const AUTH_COMMAND: &str = "auth.command";
    pub const AUTH_COMMANDS: &str = "auth.commands";
    pub const AUTH_COMMAND_TTL: &str = "auth.commandTtlSeconds";
    pub const USE_WORKTREES: &str = "threads.useWorktrees";
    pub const CHECKPOINTS: &str = "threads.checkpoints";
    pub const AUTO_COMMIT: &str = "threads.autoCommit";
    pub const AUTO_ARCHIVE_HOURS: &str = "threads.autoArchiveAfterHours";
    pub const REMOVE_WORKTREE_ON_ARCHIVE: &str = "threads.removeWorktreeOnArchive";
    pub const WHEN_FINISHED: &str = "threads.whenFinished";
    pub const UPDATE_WITH: &str = "threads.updateWith";
    pub const MERGE_REMINDER_HOURS: &str = "threads.mergeReminderHours";
    pub const MISSED_RUN_GRACE_HOURS: &str = "threads.missedRunGraceHours";
    pub const AUTO_TITLE: &str = "threads.autoTitle";
    pub const TITLE_MODEL: &str = "threads.titleModel";
    pub const AUTO_GROUP: &str = "threads.autoGroup";
    pub const SUGGEST_NEXT_STEPS: &str = "threads.suggestNextSteps";
    pub const ALLOWED_COMMANDS: &str = "permissions.allowedCommands";
    pub const COMMAND_TIMEOUT: &str = "tools.commandTimeoutSeconds";
    pub const CUSTOM_INSTRUCTIONS: &str = "instructions.custom";
    pub const PROJECT_CONTEXT: &str = "context.projectContext";
    pub const BUILD_CONTEXT_AUTOMATICALLY: &str = "context.buildAutomatically";
    pub const AUTO_REFRESH_CONTEXT: &str = "context.autoRefresh";
    pub const COMPACT_AT_TOKENS: &str = "context.compactAtTokens";
    pub const SMART_COMPACTION: &str = "context.smartCompaction";
    pub const CACHE_DURATION: &str = "context.cacheDuration";
    pub const PROJECTS_ROOT: &str = "projects.root";
    pub const WRITING_STYLE: &str = "building.writingStyle";
    pub const COLOR_THEME: &str = "appearance.colorTheme";
    pub const EDITOR_THEME: &str = "editor.theme";
    pub const MARKETPLACES: &str = "extensions.marketplaces";
    pub const RUNNERS: &str = "runners.list";
    pub const DEFAULT_RUNNER: &str = "runners.defaultTarget";
    pub const CHECK_FOR_UPDATES: &str = "extensions.checkForUpdates";
    pub const AUTO_UPDATE: &str = "extensions.autoUpdate";
    pub const AUTO_INSTALL_RUNTIMES: &str = "runtimes.autoInstall";
    pub const PREVIEW_ASSOCIATIONS: &str = "preview.associations";
    pub const DISABLED_EXTERNAL_AGENTS: &str = "externalAgents.disabled";
    pub const DISABLED_SKILLS: &str = "skills.disabled";
    pub const DISABLED_SKILLS_IN_PROJECTS: &str = "skills.disabledInProjects";
    pub const MAX_AGENT_CALLS_PER_TURN: &str = "externalAgents.maxAgentCallsPerTurn";
    pub const DOCK_BADGE: &str = "notifications.dockBadge";
    pub const LAYOUT_SUGGESTIONS: &str = "workspace.layoutSuggestions";
    pub const MULTIPLAYER_NAME: &str = "multiplayer.name";
    pub const MULTIPLAYER_ENABLED: &str = "multiplayer.enabled";
    pub const MULTIPLAYER_LISTEN: &str = "multiplayer.listen";
    pub const MULTIPLAYER_LAN: &str = "multiplayer.lan";
    pub const MULTIPLAYER_RELAYS: &str = "multiplayer.relays";
    pub const MULTIPLAYER_DEFAULT_FLOOR: &str = "multiplayer.defaultFloor";
    pub const MULTIPLAYER_DEFAULT_DAILY_BUDGET: &str = "multiplayer.defaultDailyBudget";
    pub const MULTIPLAYER_RUN_MY_SCHEDULES: &str = "multiplayer.runMySchedules";
    pub const MULTIPLAYER_KEEP_AWAKE: &str = "multiplayer.keepAwake";
    pub const MULTIPLAYER_SSO: &str = "multiplayer.sso";
}

struct Spec {
    key: &'static str,
    category: &'static str,
    title: &'static str,
    description: &'static str,
    kind: SettingKind,
    default: Value,
    applies_to: AppliesTo,
}

fn option(value: &str, label: &str, description: &str) -> EnumOption {
    EnumOption {
        value: value.into(),
        label: label.into(),
        description: description.into(),
    }
}

/// The default effort setting's value for "each model's own default".
pub const MODEL_EFFORT: &str = "model";

/// The default model setting's empty value: the best model available.
pub fn automatic_model() -> EnumOption {
    option(
        "",
        "Automatic",
        "The preferred model of the first provider with a key",
    )
}

fn integer(min: i64, max: i64) -> SettingKind {
    SettingKind::Integer {
        min: Some(min),
        max: Some(max),
    }
}

fn declarations() -> Vec<Spec> {
    use AppliesTo::{Engine, Ui};
    vec![
        Spec {
            key: keys::DEFAULT_MODEL,
            category: "Agents + Models",
            title: "Default model",
            description: "Model for new threads, as provider:model. Each thread can change it.",
            // Models come from the providers' APIs, so any id is accepted;
            // the engine fills in the current ones as suggestions.
            kind: SettingKind::Enum {
                options: vec![automatic_model()],
                open: true,
            },
            default: json!(""),
            applies_to: Engine,
        },
        Spec {
            key: keys::DEFAULT_EFFORT,
            category: "Agents + Models",
            title: "Default effort",
            description: "How hard the model thinks. Higher is slower and costs more.",
            kind: SettingKind::Enum {
                options: vec![
                    option(
                        MODEL_EFFORT,
                        "Model's default",
                        "What each model is tuned for, such as Medium on Opus 5.5",
                    ),
                    option("low", "Low", "Quick, for simple tasks"),
                    option("medium", "Medium", "Balanced; a good start for most coding"),
                    option("high", "High", "Thorough, for harder tasks"),
                    option("xhigh", "Extra high", "For hard problems"),
                    option("max", "Max", "When correctness matters more than cost"),
                ],
                open: false,
            },
            default: json!(MODEL_EFFORT),
            applies_to: Engine,
        },
        Spec {
            key: keys::DEFAULT_MODE,
            category: "Agents + Models",
            title: "Default permissions",
            description: "What new threads may do without asking.",
            kind: SettingKind::Enum {
                options: vec![
                    option(
                        "fullAuto",
                        "Auto-allow",
                        "Edit files and run commands without asking",
                    ),
                    option(
                        "autoEdit",
                        "Auto-edit",
                        "Edit freely; ask before commands that aren't read-only",
                    ),
                    option("ask", "Ask", "Ask before edits and commands"),
                ],
                open: false,
            },
            default: json!("fullAuto"),
            applies_to: Engine,
        },
        Spec {
            key: keys::SMART_MODELS,
            category: "Agents + Models",
            title: "Smart models",
            description: "Use faster, cheaper models for simple subagent work, never above the model you chose. They come from the thread's provider unless a model profile names others. Off runs everything on the thread's model.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::MODEL_PROFILE,
            category: "Agents + Models",
            title: "Model profile",
            description: "Which models smart models use for hard, everyday and quick work. A profile can mix providers. Follow the thread's provider uses the thread's own provider's models.",
            // Extensions contribute profiles (see `Additions`); the user's own
            // (`user/<id>`) are added by the engine, so any id is accepted
            // and an unknown one follows the thread's provider.
            kind: SettingKind::Enum {
                options: vec![option(
                    THREAD_PROFILE,
                    "Follow the thread's provider",
                    "Smaller models from the thread's own provider",
                )],
                open: true,
            },
            default: json!(THREAD_PROFILE),
            applies_to: Engine,
        },
        Spec {
            key: keys::MODEL_PROFILES,
            category: "Agents + Models",
            title: "Your model profiles",
            description: "Your own profiles: a model for each kind of work. Build them here, or in settings.json as a list of { id, title, tiers }, where each tier names models as provider:glob, e.g. \"anthropic:claude-sonnet-*\". Pick one as Model profile.",
            kind: SettingKind::Json,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::EFFICIENT_READS,
            category: "Agents + Models",
            title: "Efficient reads",
            description: "Agents read large files as an outline first, then only the parts they need, and skip re-reading what they already have. With smart models on, they can send a fast scout to find the relevant code. Off reads whole files.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::SHOW_REASONING,
            category: "Agents + Models",
            title: "Show the agent's reasoning",
            description: "Show summaries of the model's reasoning. Off: models that write them show short progress updates instead, which keeps threads shorter.",
            kind: SettingKind::Boolean,
            default: json!(false),
            applies_to: Engine,
        },
        Spec {
            key: keys::VISUAL_PROGRESS,
            category: "Agents + Models",
            title: "Visual progress",
            description: "Agents screenshot what they build at milestones and when they finish, and look at the screenshots to check their work. Saved as artifacts. Uses Chrome, Chromium, Brave or Edge in the background.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        // Keys from commands (`key_commands`). Settings → Providers shows them
        // per provider rather than as rows.
        Spec {
            key: keys::AUTH_COMMAND,
            category: "Providers",
            title: "Anthropic key command",
            description: "A command that prints the Anthropic API key, run instead of using a saved key. The same as Claude Code's apiKeyHelper.",
            kind: SettingKind::String { multiline: false },
            default: json!(""),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTH_COMMANDS,
            category: "Providers",
            title: "Key commands",
            description: "Commands that print other providers' keys, by provider id, e.g. { \"openai\": \"op read op://Work/OpenAI/credential\" }. A provider from an extension other than Muon's own is named <extension id>/<provider id>. Anthropic's is Anthropic key command.",
            kind: SettingKind::Json,
            default: json!({}),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTH_COMMAND_TTL,
            category: "Providers",
            title: "Run key commands again after",
            description: "Seconds a key from a command is used before the command runs again. A key the provider refuses is replaced right away. 0 runs the command for every request.",
            kind: integer(0, 86_400),
            default: json!(300),
            applies_to: Engine,
        },
        Spec {
            key: keys::USE_WORKTREES,
            category: "Threads",
            title: "Separate worktrees",
            description: "Give each thread its own git branch and worktree, so threads never touch your checkout or each other.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::CHECKPOINTS,
            category: "Threads",
            title: "Checkpoints",
            description: "Save the worktree as a commit at the end of every turn. Forking needs these.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_COMMIT,
            category: "Threads",
            title: "Commit as they go",
            description: "Agents commit their work on the thread's branch after each working step, and anything left over is committed when a turn ends. Never pushes, and never applies to your own checkout.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_ARCHIVE_HOURS,
            category: "Threads",
            title: "Move idle threads to Done",
            description: "Hours without activity before a finished thread moves to Done on its own. 0 turns this off.",
            kind: integer(0, 720),
            default: json!(24),
            applies_to: Engine,
        },
        Spec {
            key: keys::REMOVE_WORKTREE_ON_ARCHIVE,
            category: "Threads",
            title: "Clean up worktrees of done threads",
            description: "Remove a done thread's worktree folder once everything in it is committed. Its branch and history stay, and reopening the thread brings the folder back.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::WHEN_FINISHED,
            category: "Threads",
            title: "When a thread finishes",
            description: "Whether a finished thread with commits that aren't on your checkout's branch offers to merge them. Muon never merges on its own: a merge is always your click, and the thread's agent gets the branch ready first.",
            kind: SettingKind::Enum {
                options: vec![
                    option("ask", "Ask to merge", "Offer Merge above the composer"),
                    option("never", "Don't ask", "Merge from the Changes panel"),
                ],
                open: false,
            },
            default: json!("ask"),
            applies_to: Ui,
        },
        Spec {
            key: keys::UPDATE_WITH,
            category: "Threads",
            title: "Update threads by",
            description: "How the thread's agent brings new commits from your checkout's branch into its branch when you click Update, in its own worktree.",
            kind: SettingKind::Enum {
                options: vec![
                    option(
                        "merge",
                        "Merging",
                        "Keeps the thread's commits and checkpoints as they are",
                    ),
                    option(
                        "rebase",
                        "Rebasing",
                        "Replays the thread's commits on top, in a straight line",
                    ),
                ],
                open: false,
            },
            default: json!("merge"),
            applies_to: Engine,
        },
        Spec {
            key: keys::MERGE_REMINDER_HOURS,
            category: "Threads",
            title: "Remind about unmerged threads",
            description: "Hours a finished thread can sit with commits that aren't merged before Muon reminds you, once. 0 turns reminders off.",
            kind: integer(0, 168),
            default: json!(2),
            applies_to: Ui,
        },
        Spec {
            key: keys::MISSED_RUN_GRACE_HOURS,
            category: "Threads",
            title: "Catch up on missed recurring runs",
            description: "When Muon was closed or the computer asleep as a recurring schedule came round, it runs once on launch or wake if that was at most this many hours ago. Older runs are recorded as missed. 0 never catches up.",
            kind: integer(0, 168),
            default: json!(12),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_TITLE,
            category: "Threads",
            title: "Name threads automatically",
            description: "Name threads automatically with a short model call (uses a few tokens per thread). The name is checked again now and then, and changes only when the subject does. Renaming a thread yourself keeps your name.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::TITLE_MODEL,
            category: "Threads",
            title: "Model for thread names",
            description: "As provider:model. Automatic uses a cheap model from the thread's own provider.",
            kind: SettingKind::Enum {
                options: vec![option(
                    "",
                    "Automatic",
                    "A cheap model from the thread's provider",
                )],
                open: true,
            },
            default: json!(""),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_GROUP,
            category: "Threads",
            title: "Group threads automatically",
            description: "Place new threads into folders with a short model call (uses a few tokens per thread). Reuses existing folders and creates new ones when needed. Threads you move yourself stay where you put them.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::SUGGEST_NEXT_STEPS,
            category: "Threads",
            title: "Suggest next steps",
            description: "When a thread finishes, a short model call suggests one or two follow-up requests to offer under its reply (uses a few tokens per turn). Off, only Muon's own actions are offered, like Review changes and Open preview.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: "chat.collapseRevisions",
            category: "Threads",
            title: "Fold superseded attempts",
            description: "When an agent rewrites the same file several times in a turn, show its earlier attempts as one line you can expand. Steps an agent folds itself are folded either way.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
        Spec {
            key: "chat.groupRepeatedTools",
            category: "Threads",
            title: "Group repeated tool calls",
            description: "Show calls in a row that look around, like several commands, reads or searches, as one line you can expand.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
        Spec {
            key: keys::ALLOWED_COMMANDS,
            category: "Permissions",
            title: "Always-allowed commands",
            description: "Commands any project may run without asking. Exact (`make lint`) or prefix (`pnpm test *`). Never matches commands that chain or redirect.",
            kind: SettingKind::StringList,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::COMMAND_TIMEOUT,
            category: "Tools",
            title: "Command time limit",
            description: "Seconds a shell command may run unless the agent asks for longer (up to 600).",
            kind: integer(5, 600),
            default: json!(120),
            applies_to: Engine,
        },
        Spec {
            key: keys::CUSTOM_INSTRUCTIONS,
            category: "Instructions",
            title: "Custom instructions",
            description: "Added to every agent's instructions, for all projects. Applies to new threads.",
            kind: SettingKind::String { multiline: true },
            default: json!(""),
            applies_to: Engine,
        },
        Spec {
            key: keys::PROJECT_CONTEXT,
            category: "Context",
            title: "Project context",
            description: "When a project is added, an agent explores it and writes a context document that every thread starts with. Edit or rebuild it from the project overview.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::BUILD_CONTEXT_AUTOMATICALLY,
            category: "Context",
            title: "Build automatically",
            description: "Start a context agent when you open a project, and after a new project's first turn. When off, build or rebuild it yourself from the project overview; an existing document is still given to agents.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_REFRESH_CONTEXT,
            category: "Context",
            title: "Update automatically",
            description: "Update project context automatically after merges and big changes (uses tokens). Running threads get a short note about what changed. Off whenever Build automatically is off.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::COMPACT_AT_TOKENS,
            category: "Context",
            title: "Compact at",
            description: "Summarize a thread's earlier context once its prompt reaches this many tokens, or 80% of the model's context window if that's smaller. Applies to every provider: Claude summarizes on the server, other models with their provider's fast model. The summary keeps plans, decisions, failed approaches and file state.",
            kind: integer(50_000, 900_000),
            default: json!(150_000),
            applies_to: Engine,
        },
        Spec {
            key: keys::SMART_COMPACTION,
            category: "Context",
            title: "Smart compaction",
            description: "Compact at good moments rather than only at the limit: before a turn, after a pause longer than the prompt cache lasts, or after several tasks are done. Old tool outputs are cleared first, which is often enough. Off: compact only at the limit.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::CACHE_DURATION,
            category: "Context",
            title: "Prompt cache",
            description: "How long a conversation stays cached between requests. Cached input costs about a tenth as much. One hour survives longer pauses, but writing to it costs more (2× instead of 1.25× of normal input).",
            kind: SettingKind::Enum {
                options: vec![
                    option("5m", "5 minutes", "Cheapest while you work steadily"),
                    option("1h", "1 hour", "For threads you come back to after a break"),
                ],
                open: false,
            },
            default: json!("5m"),
            applies_to: Engine,
        },
        Spec {
            key: keys::WRITING_STYLE,
            category: "Writing",
            title: "Writing style",
            description: "Given to every agent: how replies, comments, commits, docs and product copy should read. Extensions add styles.",
            // Extensions contribute the other options (see `Additions`).
            kind: SettingKind::Enum {
                options: vec![option("none", "None", "No writing style")],
                open: false,
            },
            default: json!(DEFAULT_WRITING_STYLE),
            applies_to: Engine,
        },
        Spec {
            key: keys::PROJECTS_ROOT,
            category: "Projects",
            title: "Projects folder",
            description: "Where projects started from a prompt are created. `~` means your home folder.",
            kind: SettingKind::String { multiline: false },
            default: json!("~/Projects"),
            applies_to: Engine,
        },
        Spec {
            key: "appearance.theme",
            category: "Appearance",
            title: "Theme",
            description: "Light, dark, or follow the system.",
            kind: SettingKind::Enum {
                options: vec![
                    option("system", "System", "Follow macOS"),
                    option("light", "Light", ""),
                    option("dark", "Dark", ""),
                ],
                open: false,
            },
            default: json!("system"),
            applies_to: Ui,
        },
        Spec {
            key: keys::COLOR_THEME,
            category: "Appearance",
            title: "Color theme",
            description: "Colors of the interface and the code editor. Extensions add themes.",
            // The options are the contributed themes (see `Additions`). Open,
            // so a theme whose extension is off stays chosen for when it's back.
            kind: SettingKind::Enum {
                options: Vec::new(),
                open: true,
            },
            default: json!("muon.themes/muon"),
            applies_to: Ui,
        },
        Spec {
            key: "appearance.uiFont",
            category: "Appearance",
            title: "Font",
            description: "Font of interface text: Inter, which ships with Muon, or the name of a font installed on this Mac, e.g. \"SF Pro Text\". List several, separated by commas, to fall back in order.",
            kind: SettingKind::String { multiline: false },
            default: json!("Inter"),
            applies_to: Ui,
        },
        Spec {
            key: "appearance.fontSize",
            category: "Appearance",
            title: "Text size",
            description: "Base size of interface text, in pixels.",
            kind: integer(12, 20),
            default: json!(15),
            applies_to: Ui,
        },
        Spec {
            key: "appearance.codeFontSize",
            category: "Appearance",
            title: "Code size",
            description: "Size of code in editors, diffs and terminals, in pixels.",
            kind: SettingKind::Number {
                min: Some(10.0),
                max: Some(20.0),
            },
            default: json!(13.5),
            applies_to: Ui,
        },
        Spec {
            key: "workspace.activityBar",
            category: "Appearance",
            title: "Activity bar",
            description: "A strip of icons at the left of each project that shows views like Threads, Files and Search in one sidebar. Click the shown view's icon again to hide the sidebar. Views stay dock panels you can drag anywhere.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
        Spec {
            key: keys::LAYOUT_SUGGESTIONS,
            category: "Appearance",
            title: "Layout suggestions",
            description: "Agents, a project's files, and the people you share a project with may suggest a panel layout for the work, like a browser beside the thread for a website. Nothing changes until you apply it.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: "links.openIn",
            category: "Browser",
            title: "Open links in",
            description: "Where links from threads, widgets and running servers open. ⌘-click a link to open it in your browser either way.",
            kind: SettingKind::Enum {
                options: vec![
                    option("muon", "Muon", "A browser tab in the dock"),
                    option("browser", "Your browser", "The default browser on this Mac"),
                ],
                open: false,
            },
            default: json!("muon"),
            applies_to: Ui,
        },
        Spec {
            key: keys::EDITOR_THEME,
            category: "Editor",
            title: "Editor theme",
            description: "Colors of code in editors and diffs. Auto follows the color theme. Extensions add themes.",
            // The other options are the contributed editor themes (see
            // `Additions`); open for the same reason as the color theme.
            kind: SettingKind::Enum {
                options: vec![option("auto", "Auto", "Follows the color theme")],
                open: true,
            },
            default: json!("auto"),
            applies_to: Ui,
        },
        Spec {
            key: "editor.wordWrap",
            category: "Editor",
            title: "Word wrap",
            description: "Wrap long lines in the code editor.",
            kind: SettingKind::Boolean,
            default: json!(false),
            applies_to: Ui,
        },
        Spec {
            key: "editor.diffSideBySide",
            category: "Editor",
            title: "Side-by-side diffs",
            description: "Show diffs in two columns instead of one. Narrow panels use one. Remembered from the diff toggle.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
        Spec {
            key: keys::PREVIEW_ASSOCIATIONS,
            category: "Editor",
            title: "Open with",
            description: "The viewer each file type opens with, by extension, e.g. { \"csv\": \"acme.csv/table\" }. Remembered from a file's Open with choice.",
            kind: SettingKind::Json,
            default: json!({}),
            applies_to: Ui,
        },
        Spec {
            key: keys::RUNNERS,
            category: "Computers",
            title: "Runners",
            description: "Computers threads can run on besides this one: a list of { id, name, url }. Manage them from Computers; their tokens are kept with your keys.",
            kind: SettingKind::Json,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::DEFAULT_RUNNER,
            category: "Computers",
            title: "Run new threads on",
            description: "\"local\" for this computer, or a runner's id.",
            kind: SettingKind::String { multiline: false },
            default: json!(crate::protocol::LOCAL_RUNNER),
            applies_to: Engine,
        },
        // Shared projects (docs/multiplayer/). A project's own policy is
        // shared state on its host, not a setting. Your picture is a file
        // in ~/.muon/profile/, set from the row above this one.
        Spec {
            key: keys::MULTIPLAYER_NAME,
            category: "Multiplayer",
            title: "Your name",
            description: "What people in shared projects call you, unless whoever invites you gives you another name. Joining starts with it, and so does sharing from this computer for the first time.",
            kind: SettingKind::String { multiline: false },
            default: json!(""),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_ENABLED,
            category: "Multiplayer",
            title: "Shared projects",
            description: "Share projects with other people and join theirs. Turns on the first time you share or join a project.",
            kind: SettingKind::Boolean,
            default: json!(false),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_LISTEN,
            category: "Multiplayer",
            title: "Listen on",
            description: "The address and port this Mac listens on while it shares a project, as host:port. Its Tailscale address is added when it has one, and its local network address unless Same network is off.",
            kind: SettingKind::String { multiline: false },
            default: json!("127.0.0.1:7391"),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_LAN,
            category: "Multiplayer",
            title: "Same network",
            description: "While you share a project, people on the same Wi-Fi or office network can connect to this Mac directly. Sessions are encrypted either way, and only people you let in can join. Turn this off on networks you don't trust.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_RELAYS,
            category: "Multiplayer",
            title: "Relays",
            description: "Relays you run yourself (muon-relay), like wss://relay.example.org. While you share a project, this Mac stays connected to each, so people on other networks can reach it. A relay passes traffic along without being able to read it.",
            kind: SettingKind::StringList,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_DEFAULT_FLOOR,
            category: "Multiplayer",
            title: "Permissions with others",
            description: "For newly shared projects: the most a thread may do without asking once someone other than you has written in it.",
            kind: SettingKind::Enum {
                options: vec![
                    option(
                        "autoEdit",
                        "Auto-edit",
                        "Edit freely; ask an approver before commands that aren't read-only",
                    ),
                    option("ask", "Ask", "Ask an approver before edits and commands"),
                ],
                open: false,
            },
            default: json!("autoEdit"),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_DEFAULT_DAILY_BUDGET,
            category: "Multiplayer",
            title: "Daily budget per person",
            description: "For newly shared projects whose turns use this Mac's keys: what each person may spend a day, in US dollars.",
            kind: SettingKind::Number {
                min: Some(0.0),
                max: Some(1000.0),
            },
            default: json!(5),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_RUN_MY_SCHEDULES,
            category: "Multiplayer",
            title: "Run my scheduled threads",
            description: "Run the scheduled threads you set up in shared projects on your account when they're due and this Mac is on.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_KEEP_AWAKE,
            category: "Multiplayer",
            title: "Keep awake while shared",
            description: "Keep this Mac from going to sleep while people are connected to a project it shares, or its agents are working. The display still turns off.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::MULTIPLAYER_SSO,
            category: "Multiplayer",
            title: "Company sign-in",
            description: "For a computer that hosts for a team: the identity provider people sign in with ({ issuer, clientId, domains, groups, rules }), so they get in without invites. See docs/multiplayer/sso.md. A client secret goes in with `muon-runner sso set-secret`, never here.",
            kind: SettingKind::Json,
            default: json!({}),
            applies_to: Engine,
        },
        Spec {
            key: keys::MARKETPLACES,
            category: "Marketplace",
            title: "Marketplaces",
            description: "Where extensions come from: a list of { id, name, url, enabled }. Manage them from Extensions.",
            kind: SettingKind::Json,
            default: serde_json::to_value(default_marketplaces()).expect("sources serialize"),
            applies_to: Engine,
        },
        Spec {
            key: keys::CHECK_FOR_UPDATES,
            category: "Marketplace",
            title: "Check for updates",
            description: "Look for extension updates at startup and once a day.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_UPDATE,
            category: "Marketplace",
            title: "Update automatically",
            description: "Install updates that ask for nothing new. Updates that add permissions always ask first.",
            kind: SettingKind::Boolean,
            default: json!(false),
            applies_to: Engine,
        },
        Spec {
            key: keys::AUTO_INSTALL_RUNTIMES,
            category: "Marketplace",
            title: "Install runtimes automatically",
            description: "When an extension needs uv or Node and it isn't installed, download the official release into ~/.muon/runtimes. Off: the extension reports what's missing.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: keys::DISABLED_SKILLS,
            category: "Skills",
            title: "Turned off everywhere",
            description: "Skills agents don't get in any project, by name. Turn skills on and off from the Skills panel.",
            kind: SettingKind::StringList,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::DISABLED_SKILLS_IN_PROJECTS,
            category: "Skills",
            title: "Turned off in projects",
            description: "Skills agents don't get in one project: project ids to lists of skill names, e.g. { \"p_123\": [\"deploy\"] }.",
            kind: SettingKind::Json,
            default: json!({}),
            applies_to: Engine,
        },
        Spec {
            key: keys::DISABLED_EXTERNAL_AGENTS,
            category: "External agents",
            title: "Turned off",
            description: "External agents that can't be mentioned, by id (`acme.river/river`, or the file's id). Threads they're in keep their history.",
            kind: SettingKind::StringList,
            default: json!([]),
            applies_to: Engine,
        },
        Spec {
            key: keys::MAX_AGENT_CALLS_PER_TURN,
            category: "External agents",
            title: "Agent calls per turn",
            description: "How many times the thread's agent may ask external agents on its own in one turn before it pauses and reports back.",
            kind: integer(1, 50),
            default: json!(5),
            applies_to: Engine,
        },
        Spec {
            key: "notifications.native",
            category: "Notifications",
            title: "System notifications",
            description: "Notify when an agent finishes or needs you while Muon isn't focused.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
        Spec {
            key: keys::DOCK_BADGE,
            category: "Notifications",
            title: "Dock badge",
            description: "Show on Muon's Dock icon how many threads and people are waiting on you. macOS only.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Engine,
        },
        Spec {
            key: "updates.checkAutomatically",
            category: "Updates",
            title: "Check for updates automatically",
            description: "Look for a new version at launch and every few hours, and download it in the background. It installs only when you restart.",
            kind: SettingKind::Boolean,
            default: json!(true),
            applies_to: Ui,
        },
    ]
}

/// What active extensions add to the settings registry.
#[derive(Debug, Clone, Default)]
pub struct Additions {
    /// Their own settings, each with its `extension_id`.
    pub settings: Vec<SettingSpec>,
    /// Options for `building.writingStyle`: `<extensionId>/<styleId>`.
    pub writing_styles: Vec<EnumOption>,
    /// Options for `appearance.colorTheme`: `<extensionId>/<themeId>`.
    pub color_themes: Vec<EnumOption>,
    /// Options for `editor.theme`: `<extensionId>/<themeId>`.
    pub editor_themes: Vec<EnumOption>,
    /// Options for `agent.modelProfile`: `<extensionId>/<profileId>`.
    pub model_profiles: Vec<EnumOption>,
    /// Keys of extensions that are installed but not active, with the
    /// extension's name, so their values are kept rather than called unknown.
    pub inactive_keys: Vec<(String, String)>,
}

/// Every setting: the core declarations, completed with what extensions add.
pub fn specs(additions: &Additions) -> Vec<SettingSpec> {
    let mut specs: Vec<SettingSpec> = declarations()
        .into_iter()
        .map(|s| SettingSpec {
            key: s.key.into(),
            category: s.category.into(),
            title: s.title.into(),
            description: s.description.into(),
            kind: s.kind,
            default: s.default,
            applies_to: s.applies_to,
            extension_id: None,
        })
        .collect();
    for spec in &mut specs {
        let added = match spec.key.as_str() {
            keys::WRITING_STYLE => &additions.writing_styles,
            keys::COLOR_THEME => &additions.color_themes,
            keys::EDITOR_THEME => &additions.editor_themes,
            keys::MODEL_PROFILE => &additions.model_profiles,
            _ => continue,
        };
        if let SettingKind::Enum { options, .. } = &mut spec.kind {
            options.extend(added.iter().cloned());
        }
    }
    specs.extend(additions.settings.iter().cloned());
    specs
}

/// The declared default of one of Muon's own settings.
fn core_default(key: &str) -> Option<Value> {
    declarations()
        .into_iter()
        .find(|s| s.key == key)
        .map(|s| s.default)
}

/// Whether `key` is one of Muon's own settings, which extensions can't declare.
pub fn is_core_key(key: &str) -> bool {
    declarations().iter().any(|s| s.key == key)
}

/// Why `value` isn't acceptable for `spec`, if it isn't.
fn check_setting(spec: &SettingSpec, value: &Value) -> Result<(), String> {
    if spec.key == keys::AUTH_COMMANDS {
        return check_key_commands(value);
    }
    if spec.key == keys::MARKETPLACES {
        return serde_json::from_value::<Vec<MarketplaceSource>>(value.clone())
            .map(drop)
            .map_err(|e| format!("expected a list of {{ id, name, url, enabled }}: {e}"));
    }
    if spec.key == keys::RUNNERS {
        return serde_json::from_value::<Vec<crate::runners::RunnerEntry>>(value.clone())
            .map(drop)
            .map_err(|e| format!("expected a list of {{ id, name, url }}: {e}"));
    }
    if spec.key == keys::MODEL_PROFILES {
        return check_user_profiles(value);
    }
    if spec.key == keys::DISABLED_SKILLS_IN_PROJECTS {
        return serde_json::from_value::<std::collections::BTreeMap<String, Vec<String>>>(
            value.clone(),
        )
        .map(drop)
        .map_err(|_| "expected an object of project ids and lists of skill names".into());
    }
    if spec.key == keys::PREVIEW_ASSOCIATIONS {
        let viewers = value
            .as_object()
            .map(|map| map.values().all(Value::is_string));
        return match viewers {
            Some(true) => Ok(()),
            _ => Err("expected an object of file extensions and viewer ids".into()),
        };
    }
    check(&spec.kind, value)
}

/// Why `auth.commands` isn't an object of provider ids and commands, if it
/// isn't. Anthropic's command has its own setting, so a provider's command
/// is always in one place, and a lock on either key can't be sidestepped.
fn check_key_commands(value: &Value) -> Result<(), String> {
    let commands: std::collections::BTreeMap<String, String> =
        serde_json::from_value(value.clone())
            .map_err(|_| "expected an object of provider ids and commands".to_owned())?;
    if commands.contains_key(crate::provider::DEFAULT_PROVIDER) {
        return Err(format!(
            "Anthropic's command goes in \"{}\"",
            keys::AUTH_COMMAND
        ));
    }
    Ok(())
}

/// Why `agent.modelProfiles` isn't a list of valid profiles, if it isn't.
fn check_user_profiles(value: &Value) -> Result<(), String> {
    let profiles: Vec<ModelProfile> = serde_json::from_value(value.clone())
        .map_err(|e| format!("expected a list of {{ id, title, tiers }}: {e}"))?;
    let mut seen = std::collections::HashSet::new();
    for (i, profile) in profiles.iter().enumerate() {
        if !seen.insert(profile.id.as_str()) {
            return Err(format!("[{i}].id: \"{}\" is used twice", profile.id));
        }
        if let Some((field, problem)) = profile.problems().into_iter().next() {
            return Err(format!("[{i}].{field}: {problem}"));
        }
    }
    Ok(())
}

/// Effective setting values: the file's valid entries over the defaults.
pub struct Prefs {
    values: Map<String, Value>,
}

/// What reading settings.json found.
pub struct Loaded {
    pub prefs: Prefs,
    /// Keys explicitly set (and valid) in the file.
    pub explicit: Vec<String>,
    pub problems: Vec<String>,
    /// Keys the organization locked (managed.json), which the user can't change.
    pub locked: Vec<String>,
}

/// settings.json's valid entries over the defaults.
pub fn load(text: &str, additions: &Additions) -> Loaded {
    load_managed(text, additions, &Managed::default())
}

/// Settings Muon no longer has. A saved one is passed over quietly: what it
/// turned off is now simply how Muon works, so there's nothing to fix.
/// `threads.fixConflicts`: conflicts are always the agent's, as part of Merge.
const RETIRED: &[&str] = &["threads.fixConflicts"];

/// [`load`], with the organization's managed settings: their values
/// replace the defaults, the user's file overrides those that aren't
/// locked, and a locked key always takes the organization's value (or the
/// default, when it sets none).
pub fn load_managed(text: &str, additions: &Additions, managed: &Managed) -> Loaded {
    let specs = specs(additions);
    let mut values: Map<String, Value> = specs
        .iter()
        .map(|s| (s.key.clone(), s.default.clone()))
        .collect();
    let mut explicit = Vec::new();
    let mut problems: Vec<String> = managed.problem.iter().cloned().collect();
    for (key, value) in &managed.settings {
        match specs.iter().find(|s| s.key == *key) {
            // An extension's setting while the extension is off.
            None if additions.inactive_keys.iter().any(|(k, _)| k == key) => {}
            None => problems.push(format!(
                "Your organization sets \"{key}\", which isn't a setting (ignored)"
            )),
            Some(spec) => match check_setting(spec, value) {
                Ok(()) => {
                    values.insert(key.clone(), value.clone());
                }
                Err(why) => {
                    problems.push(format!("Your organization's \"{key}\": {why} (ignored)"))
                }
            },
        }
    }
    let file = match parse_object(text) {
        Ok(file) => file,
        Err(error) => {
            problems.push(error);
            Map::new()
        }
    };
    for (key, value) in file {
        if managed.is_locked(&key) {
            problems.push(format!("\"{key}\" is set by your organization (ignored)"));
            continue;
        }
        let owner = additions.inactive_keys.iter().find(|(k, _)| *k == key);
        match (specs.iter().find(|s| s.key == key), owner) {
            (None, Some((_, name))) => {
                problems.push(format!("\"{key}\" belongs to {name}, which is disabled"))
            }
            (None, None) if RETIRED.contains(&key.as_str()) => {}
            (None, None) => problems.push(format!("Unknown setting \"{key}\" (ignored)")),
            (Some(spec), _) => match check_setting(spec, &value) {
                Ok(()) => {
                    explicit.push(key.clone());
                    values.insert(key, value);
                }
                Err(why) => problems.push(format!("\"{key}\": {why} (using the default)")),
            },
        }
    }
    let locked = managed
        .lock
        .iter()
        .filter(|key| specs.iter().any(|s| s.key == **key))
        .cloned()
        .collect();
    Loaded {
        prefs: Prefs { values },
        explicit,
        problems,
        locked,
    }
}

/// The file's top-level object. An empty file counts as `{}`.
pub fn parse_object(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("settings.json must contain a JSON object".into()),
        Err(e) => Err(format!("settings.json isn't valid JSON: {e}")),
    }
}

/// The file text after setting `key` to `value` (or removing it, for `None`).
pub fn with_setting(
    text: &str,
    key: &str,
    value: Option<Value>,
    additions: &Additions,
) -> Result<String, String> {
    let specs = specs(additions);
    let spec = specs
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| format!("Unknown setting \"{key}\""))?;
    let mut file = parse_object(text)?;
    match value {
        Some(value) => {
            check_setting(spec, &value).map_err(|why| format!("\"{key}\": {why}"))?;
            file.insert(key.to_owned(), value);
        }
        None => {
            file.shift_remove(key);
        }
    }
    let mut text =
        serde_json::to_string_pretty(&Value::Object(file)).expect("a JSON object serializes");
    text.push('\n');
    Ok(text)
}

impl Prefs {
    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn bool(&self, key: &str) -> bool {
        self.values
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or_default()
    }

    /// A number setting. A key without a value (`Prefs` built without its
    /// spec) falls back to the core default, never to 0: a 0 s command
    /// timeout or compaction threshold would break every run.
    pub fn u64(&self, key: &str) -> u64 {
        self.values
            .get(key)
            .and_then(Value::as_u64)
            .or_else(|| core_default(key)?.as_u64())
            .unwrap_or_default()
    }

    pub fn str(&self, key: &str) -> &str {
        self.values
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    pub fn strings(&self, key: &str) -> Vec<String> {
        self.values
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Deserialize a setting into a typed value (enums map onto protocol types).
    pub fn get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_value(self.values.get(key)?.clone()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PermissionMode;

    #[test]
    fn a_number_without_a_value_is_its_default_not_zero() {
        let prefs = Prefs { values: Map::new() };
        assert_eq!(prefs.u64(keys::COMMAND_TIMEOUT), 120);
        assert_eq!(prefs.u64("acme.unknown"), 0);
    }

    #[test]
    fn the_activity_bar_is_on_by_default() {
        let specs = specs(&Additions::default());
        let spec = specs.iter().find(|s| s.key == "workspace.activityBar");
        assert_eq!(spec.map(|s| &s.default), Some(&json!(true)));
    }

    #[test]
    fn links_open_in_muon_by_default() {
        let specs = specs(&Additions::default());
        let spec = specs.iter().find(|s| s.key == "links.openIn").unwrap();
        assert_eq!(spec.default, json!("muon"));
        assert!(check(&spec.kind, &json!("browser")).is_ok());
        assert!(check(&spec.kind, &json!("chrome")).is_err());
    }

    #[test]
    fn defaults_apply_and_bad_entries_are_reported() {
        let loaded = load(
            r#"{ "threads.checkpoints": false, "tools.commandTimeoutSeconds": 9999, "nope": 1 }"#,
            &Additions::default(),
        );
        assert!(!loaded.prefs.bool(keys::CHECKPOINTS));
        assert_eq!(
            loaded.prefs.u64(keys::COMMAND_TIMEOUT),
            120,
            "out of range falls back to the default"
        );
        assert_eq!(
            loaded.prefs.get::<PermissionMode>(keys::DEFAULT_MODE),
            Some(PermissionMode::FullAuto)
        );
        assert_eq!(loaded.explicit, vec![keys::CHECKPOINTS]);
        assert_eq!(loaded.problems.len(), 2);
    }

    #[test]
    fn a_retired_setting_is_passed_over_quietly() {
        let loaded = load(
            r#"{ "threads.fixConflicts": false, "threads.checkpoints": false }"#,
            &Additions::default(),
        );
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.explicit, vec![keys::CHECKPOINTS]);
        assert!(!loaded.prefs.values.contains_key("threads.fixConflicts"));
    }

    #[test]
    fn a_saved_automatic_merge_reads_as_ask() {
        // "Merge automatically" was an option once; Muon no longer merges on its own.
        let loaded = load(
            r#"{ "threads.whenFinished": "merge" }"#,
            &Additions::default(),
        );
        assert_eq!(loaded.prefs.str(keys::WHEN_FINISHED), "ask");
        assert!(loaded.explicit.is_empty());
    }

    #[test]
    fn with_setting_validates_and_preserves_other_entries() {
        let none = Additions::default();
        let text = with_setting(
            "{\n  \"editor.wordWrap\": true\n}",
            keys::DEFAULT_MODE,
            Some(json!("ask")),
            &none,
        )
        .unwrap();
        assert!(text.find("editor.wordWrap").unwrap() < text.find(keys::DEFAULT_MODE).unwrap());
        assert!(with_setting(&text, keys::DEFAULT_MODE, Some(json!("sometimes")), &none).is_err());
        let removed = with_setting(&text, keys::DEFAULT_MODE, None, &none).unwrap();
        assert!(!removed.contains(keys::DEFAULT_MODE));
        assert!(with_setting("{}", "unknown.key", Some(json!(1)), &none).is_err());
    }

    #[test]
    fn invalid_json_is_a_problem_not_a_crash() {
        let loaded = load("{ not json", &Additions::default());
        assert_eq!(loaded.problems.len(), 1);
        assert!(loaded.prefs.bool(keys::USE_WORKTREES));
    }

    fn web_kit() -> Additions {
        Additions {
            settings: vec![SettingSpec {
                key: "webKit.notes".into(),
                category: "Web kit".into(),
                title: "Notes".into(),
                description: String::new(),
                kind: SettingKind::Boolean,
                default: json!(true),
                applies_to: AppliesTo::Engine,
                extension_id: Some("acme.web-kit".into()),
            }],
            writing_styles: vec![option("acme.web-kit/terse", "Terse", "")],
            color_themes: Vec::new(),
            editor_themes: Vec::new(),
            model_profiles: Vec::new(),
            inactive_keys: vec![("other.key".into(), "Other".into())],
        }
    }

    #[test]
    fn the_users_model_profiles_are_checked() {
        let profile =
            |id: &str, fast: &str| json!({ "id": id, "title": "Mine", "tiers": { "fast": fast } });
        let text = |profiles: Value| json!({ keys::MODEL_PROFILES: profiles }).to_string();
        let good = load(
            &text(json!([profile("cheap", "ollama:qwen3*")])),
            &Additions::default(),
        );
        assert!(good.problems.is_empty(), "{:?}", good.problems);
        assert_eq!(good.prefs.str(keys::MODEL_PROFILE), THREAD_PROFILE);
        for (profiles, why) in [
            (json!([profile("a", "no-provider")]), "[0].tiers.fast[0]"),
            (
                json!([profile("a", "x:y"), profile("a", "x:z")]),
                "[1].id: \"a\" is used twice",
            ),
            (json!({ "a": 1 }), "expected a list"),
        ] {
            let loaded = load(&text(profiles), &Additions::default());
            assert!(
                loaded.problems.iter().any(|p| p.contains(why)),
                "{why}: {:?}",
                loaded.problems
            );
        }
    }

    #[test]
    fn extensions_add_settings_and_writing_styles() {
        let additions = web_kit();
        let loaded = load(
            r#"{ "webKit.notes": false, "building.writingStyle": "acme.web-kit/terse", "other.key": 1 }"#,
            &additions,
        );
        assert!(!loaded.prefs.bool("webKit.notes"));
        assert_eq!(loaded.prefs.str(keys::WRITING_STYLE), "acme.web-kit/terse");
        assert_eq!(
            loaded.problems,
            ["\"other.key\" belongs to Other, which is disabled"]
        );
        let core_only = load(
            r#"{ "building.writingStyle": "acme.web-kit/terse" }"#,
            &Additions::default(),
        );
        assert_eq!(
            core_only.prefs.str(keys::WRITING_STYLE),
            DEFAULT_WRITING_STYLE
        );
        assert!(is_core_key(keys::WRITING_STYLE) && !is_core_key("webKit.notes"));
    }

    #[test]
    fn preview_associations_map_extensions_to_viewers() {
        let none = Additions::default();
        let good = json!({ "csv": "acme.csv/table" });
        assert!(with_setting("{}", keys::PREVIEW_ASSOCIATIONS, Some(good), &none).is_ok());
        let bad = json!({ "csv": 1 });
        assert!(with_setting("{}", keys::PREVIEW_ASSOCIATIONS, Some(bad), &none).is_err());
        assert!(with_setting("{}", keys::PREVIEW_ASSOCIATIONS, Some(json!([])), &none).is_err());
    }

    #[test]
    fn skills_off_in_projects_must_map_projects_to_names() {
        let none = Additions::default();
        let key = keys::DISABLED_SKILLS_IN_PROJECTS;
        let good = json!({ "p_1": ["deploy", "review"] });
        assert!(with_setting("{}", key, Some(good), &none).is_ok());
        assert!(with_setting("{}", key, Some(json!({ "p_1": "deploy" })), &none).is_err());
        assert!(with_setting("{}", key, Some(json!(["deploy"])), &none).is_err());
    }

    #[test]
    fn marketplaces_must_be_a_list_of_sources() {
        let none = Additions::default();
        let good =
            json!([{ "id": "acme", "name": "Acme", "url": "https://x.dev/v1", "enabled": false }]);
        assert!(with_setting("{}", keys::MARKETPLACES, Some(good), &none).is_ok());
        assert!(
            with_setting("{}", keys::MARKETPLACES, Some(json!([{ "url": 1 }])), &none).is_err()
        );
        let defaults = load("", &none);
        assert_eq!(
            defaults
                .prefs
                .get::<Vec<MarketplaceSource>>(keys::MARKETPLACES)
                .unwrap()[0]
                .id,
            "muon"
        );
    }
}
