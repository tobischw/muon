//! When an agent may act without asking, and the plumbing for asking.
//!
//! Reads never ask. Known read-only commands (`git status`, `ls`, `rg`…) never
//! ask. Everything else depends on the agent's mode and the project's saved
//! "Always allow" rules, so the user only sees prompts that matter.

mod command_paths;
mod external_contact;
mod external_files;

use serde::{Deserialize, Serialize};

pub use self::external_contact::{AgentContactRule, contact_policy, set_contact_rule};
pub use self::external_files::{
    ExternalFileRule, FileGate, FileVerdict, FilesDecl, check_file_glob, file_policy,
    remember_file_glob, set_file_rule,
};
use crate::hooks::project_file::HookFileDecision;
use crate::mcp::ServerDecision;
use crate::pending::Pending;
use crate::protocol::{PermissionDecision, PermissionMode};
use crate::tools::{Access, Roots};
use command_paths::{Operands, PathScope};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRules {
    pub allow_edits: bool,
    /// Command patterns: exact (`make lint`) or prefix (`pnpm test *`).
    pub commands: Vec<String>,
    /// Tools whose every call is allowed, e.g. `mcp__fetch__fetch`.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Whether each server in the project's `.mcp.json` may run.
    #[serde(default)]
    pub project_servers: Vec<ServerDecision>,
    /// Whether the hooks in each of the project's hook files may run.
    #[serde(default)]
    pub project_hooks: Vec<HookFileDecision>,
    /// Per external agent: which files it may be sent (docs/external-agents.md §8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external_files: Vec<ExternalFileRule>,
    /// Per external agent: may the thread's agent ask it on its own (§9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_initiated: Vec<AgentContactRule>,
    /// Agents may change the project's shared `MEMORY.md` without asking.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_shared_memory: bool,
}

pub const EDIT_RULE_LABEL: &str = "file edits in this project";
pub const SHARED_MEMORY_RULE_LABEL: &str = "changes to this project's MEMORY.md";

/// What a call is allowed by: the shell command it runs (and where its
/// paths may lead without asking), or else its tool.
#[derive(Debug, Clone, Copy)]
pub enum Subject<'a> {
    Command(&'a str, &'a Roots),
    Tool(&'a str),
}

/// What "Always allow" saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    Edits,
    /// A command pattern.
    Command(String),
    /// Every call to one tool.
    Tool(String),
    /// Changes to the project's shared memory file.
    SharedMemory,
}

impl Rule {
    /// How the permission prompt shows it: "Always allow `<label>`".
    pub fn label(&self) -> &str {
        match self {
            Rule::Edits => EDIT_RULE_LABEL,
            Rule::SharedMemory => SHARED_MEMORY_RULE_LABEL,
            Rule::Command(pattern) => pattern,
            Rule::Tool(name) => name,
        }
    }

    /// Whether the commands it allows run code from the project (a build or
    /// test), which the agent may have changed: the prompt says so.
    pub fn runs_project_code(&self) -> bool {
        matches!(self, Rule::Command(pattern) if runs_project_code(pattern))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask { suggested_rule: Option<Rule> },
}

/// `mode`, or `floor` where that's stricter: the multiplayer floor, the
/// loosest mode a shared-input turn may run in (docs/multiplayer/protocol.md §8.5).
pub fn no_looser_than(mode: PermissionMode, floor: PermissionMode) -> PermissionMode {
    let looseness = |mode| match mode {
        PermissionMode::Ask => 0,
        PermissionMode::AutoEdit => 1,
        PermissionMode::FullAuto => 2,
    };
    if looseness(mode) > looseness(floor) {
        floor
    } else {
        mode
    }
}

pub fn evaluate(
    mode: PermissionMode,
    access: Access,
    subject: Subject,
    rules: &ProjectRules,
) -> Verdict {
    match (access, mode) {
        (Access::Read, _) | (_, PermissionMode::FullAuto) => Verdict::Allow,
        (Access::Edit, PermissionMode::AutoEdit) => Verdict::Allow,
        (Access::Edit, PermissionMode::Ask) if rules.allow_edits => Verdict::Allow,
        (Access::Edit, PermissionMode::Ask) => Verdict::Ask {
            suggested_rule: Some(Rule::Edits),
        },
        (Access::Execute, _) => match subject {
            Subject::Command(command, roots) => evaluate_command(command.trim(), roots, rules),
            Subject::Tool(name) if rules.tools.iter().any(|t| t == name) => Verdict::Allow,
            Subject::Tool(name) => Verdict::Ask {
                suggested_rule: Some(Rule::Tool(name.to_owned())),
            },
        },
    }
}

fn evaluate_command(command: &str, roots: &Roots, rules: &ProjectRules) -> Verdict {
    let scope = PathScope::new(roots);
    let ruled = || {
        let words = simple_command(command)?;
        let covered = rules
            .commands
            .iter()
            .any(|rule| match rule_match(rule, &words) {
                None => false,
                Some(Match::Exact) => true,
                Some(Match::Prefix(len)) => prefix_rule_covers(&words[len..], &scope),
            });
        Some(covered && !scope.names_secret(&words))
    };
    if is_read_only(command, &scope) || ruled() == Some(true) {
        Verdict::Allow
    } else {
        Verdict::Ask {
            suggested_rule: suggest_rule(command).map(Rule::Command),
        }
    }
}

/// Whether an agent may change the project's shared `MEMORY.md`. It's a
/// file outside the worktree that teammates see, so the thread's mode never
/// applies: only the user's "Always allow" for the project.
pub fn shared_memory_policy(rules: &ProjectRules) -> Verdict {
    if rules.allow_shared_memory {
        Verdict::Allow
    } else {
        Verdict::Ask {
            suggested_rule: Some(Rule::SharedMemory),
        }
    }
}

/// Record an "Always allow" decision. Returns false if there was nothing to save.
pub fn remember(rules: &mut ProjectRules, rule: &Rule) -> bool {
    match rule {
        Rule::Edits => !std::mem::replace(&mut rules.allow_edits, true),
        Rule::SharedMemory => !std::mem::replace(&mut rules.allow_shared_memory, true),
        Rule::Command(pattern) => add_once(&mut rules.commands, pattern),
        Rule::Tool(name) => add_once(&mut rules.tools, name),
    }
}

fn add_once(list: &mut Vec<String>, item: &str) -> bool {
    let new = !list.iter().any(|existing| existing == item);
    if new {
        list.push(item.to_owned());
    }
    new
}

/// A word of a parsed command.
#[derive(Debug, Default)]
struct Word {
    text: String,
    /// Has an unquoted glob that could expand into a flag: one with no literal
    /// text before it (`*`), or after a leading dash (`--p*`). `src/*.rs`
    /// can only expand to paths under `src/`.
    glob: bool,
    /// Has any unquoted glob, so it may expand to other paths.
    pattern: bool,
}

/// Split a command into pipeline stages of words, or `None` if it uses any
/// shell syntax beyond plain words, quotes, backslash escapes, globs and `|`.
/// Unquoted characters are allowlisted, so chaining, redirection, every
/// substitution form (`$(…)`, `${…}`, backticks, `<(…)`, `=(…)`, here-strings),
/// brace expansion, zsh glob qualifiers and comments are all rejected.
fn parse_pipeline(command: &str) -> Option<Vec<Vec<Word>>> {
    // Newlines separate commands, and backslash-newline joins words.
    if command.contains(['\n', '\r', '\0']) {
        return None;
    }
    let mut stages = vec![Vec::new()];
    let mut word: Option<Word> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => stages.last_mut()?.extend(word.take()),
            '|' => {
                stages.last_mut()?.extend(word.take());
                stages.push(Vec::new());
            }
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.text.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => {
                            let next = chars.next()?;
                            // Inside double quotes a backslash only escapes these.
                            if !matches!(next, '"' | '\\' | '$' | '`') {
                                word.text.push('\\');
                            }
                            word.text.push(next);
                        }
                        c => word.text.push(c),
                    }
                }
            }
            '\\' => word.get_or_insert_default().text.push(chars.next()?),
            '*' | '?' | '[' | ']' | '^' => {
                let word = word.get_or_insert_default();
                word.glob |= word.text.is_empty() || word.text.starts_with('-');
                word.pattern = true;
                word.text.push(c);
            }
            // zsh expands a leading `=` (`=cmd`, `=(…)`).
            '=' if word.is_none() => return None,
            c if c.is_alphanumeric() || "-_./,:=+@%~".contains(c) => {
                word.get_or_insert_default().text.push(c);
            }
            _ => return None,
        }
    }
    stages.last_mut()?.extend(word);
    stages
        .iter()
        .all(|stage| !stage.is_empty())
        .then_some(stages)
}

/// The words of a command without pipes or other shell syntax.
fn simple_command(command: &str) -> Option<Vec<Word>> {
    let mut stages = parse_pipeline(command)?;
    (stages.len() == 1).then(|| stages.remove(0))
}

/// Whether `command` is exactly one of `allowed`, word for word, with no
/// shell syntax beyond words and quotes and no globs. Muon allows such
/// commands for a single task the user started (merging a thread into
/// their checkout), and their words can be paths with spaces, which rule
/// patterns can't hold.
pub fn is_one_of(command: &str, allowed: &[Vec<String>]) -> bool {
    let Some(words) = simple_command(command.trim()) else {
        return false;
    };
    !words.iter().any(|w| w.pattern)
        && allowed
            .iter()
            .any(|a| a.len() == words.len() && a.iter().zip(&words).all(|(a, w)| *a == w.text))
}

/// An option that makes an otherwise read-only command write or execute.
enum Flag {
    /// `--name`, `--name=…`, or an abbreviation (git and GNU tools accept those).
    Long(&'static str),
    /// `-x`, also inside a cluster such as `-rx`.
    Short(char),
}

impl Flag {
    fn matches(&self, arg: &str) -> bool {
        match *self {
            Flag::Long(name) => arg.strip_prefix("--").is_some_and(|rest| {
                let given = rest.split('=').next().unwrap_or_default();
                !given.is_empty() && name.starts_with(given)
            }),
            Flag::Short(letter) => arg
                .strip_prefix('-')
                .is_some_and(|rest| !rest.starts_with('-') && rest.contains(letter)),
        }
    }
}

enum Args {
    /// Any arguments except these flags. Globs are allowed only when no flag
    /// is dangerous, since a file name could expand into one.
    Except(&'static [Flag]),
    /// Only these exact arguments.
    Only(&'static [&'static str]),
    /// Operands, and only these options. For commands that recurse or take
    /// lists of files, where one obscure flag (following symlinks, reading
    /// file names from a file) reaches past the paths given: an option not
    /// listed asks.
    Options(Options),
}

/// The options a command may take without asking.
struct Options {
    /// Letters that stand alone or cluster (`-rn`). A dash and digits only
    /// (`-5`) is a number, which none of these commands reads as a path.
    letters: &'static str,
    /// Letters that take a value, attached (`-A3`) or as the next word,
    /// on every platform. The value is never a file.
    valued: &'static str,
    /// `--name` or `--name=value`, spelled out in full: an abbreviation
    /// could stand for an option that isn't listed.
    long: &'static [&'static str],
    /// Single-dash words (`find -name`), exactly.
    words: &'static [&'static str],
}

impl Options {
    fn allow(&self, option: &str) -> bool {
        if self.words.contains(&option) {
            return true;
        }
        if let Some(long) = option.strip_prefix("--") {
            let name = long.split('=').next().unwrap_or_default();
            return self.long.contains(&name);
        }
        let letters = option.strip_prefix('-').unwrap_or(option);
        if letters.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        for letter in letters.chars() {
            if self.valued.contains(letter) {
                // The rest is its value.
                return true;
            }
            if !self.letters.contains(letter) {
                return false;
            }
        }
        true
    }

    /// Whether every option in `args` is listed. After `--` all are operands.
    fn allow_all(&self, args: &[Word]) -> bool {
        let mut operands_only = false;
        args.iter().all(|arg| {
            let text = arg.text.as_str();
            if operands_only || text == "-" || !text.starts_with('-') {
                return true;
            }
            if text == "--" {
                operands_only = true;
                return true;
            }
            self.allow(text)
        })
    }
}

/// A command (with subcommand) that only reads, given acceptable arguments.
///
/// Nothing here may run code a project file controls: an agent in Auto-edit
/// can write those files without asking. So `cargo` is out (`.cargo/config.toml`
/// sets `build.rustc-wrapper`, which even `cargo metadata` runs), as are
/// `node`, `python` and friends (version-manager shims read project files like
/// `.mise.toml`), `make`, `gradle` and package scripts. Read-only git stays:
/// the config it runs code from (`core.fsmonitor`, `diff.external`, textconv
/// drivers) lives in `.git`, which the file tools refuse to write, aliases
/// can't shadow built-in subcommands, and with no terminal there's no pager.
struct ReadOnly {
    words: &'static [&'static str],
    args: Args,
    operands: Operands,
}

/// Reads its operands as files, so they must stay inside the roots.
const fn read_only(words: &'static [&'static str], args: Args) -> ReadOnly {
    ReadOnly {
        words,
        args,
        operands: Operands::Paths,
    }
}

/// Takes a pattern, then files (`grep`, `rg`).
const fn search(words: &'static [&'static str], args: Args) -> ReadOnly {
    ReadOnly {
        words,
        args,
        operands: Operands::PatternThenPaths,
    }
}

/// Reads no files (`echo`, `which`).
const fn prints(words: &'static [&'static str]) -> ReadOnly {
    ReadOnly {
        words,
        args: ANY_ARGS,
        operands: Operands::Ignored,
    }
}

const ANY_ARGS: Args = Args::Except(&[]);
const GIT_OUTPUT: Args = Args::Except(&[Flag::Long("output"), Flag::Short('o')]);

// Options that follow symlinks while recursing are never listed: a link in
// the project could lead anywhere, and only the paths given are checked. Nor
// are those that read file names from a file (`--files0-from`), write
// (`sort -o`, `tree -o`), or run programs (`rg --pre`, `rg -z`).
const LS: Options = Options {
    letters: "1aAbBcCdfFgGhiklmnopqrRsStuUvxX@e",
    valued: "",
    long: &[
        "all",
        "almost-all",
        "block-size",
        "classify",
        "color",
        "directory",
        "file-type",
        "format",
        "full-time",
        "group-directories-first",
        "human-readable",
        "ignore-backups",
        "indicator-style",
        "inode",
        "kibibytes",
        "literal",
        "no-group",
        "numeric-uid-gid",
        "quoting-style",
        "recursive",
        "reverse",
        "si",
        "size",
        "sort",
        "time",
        "time-style",
        "width",
    ],
    words: &[],
};

const GREP: Options = Options {
    letters: "abcEFGhHiIlLnoqrsUvVwxz",
    valued: "ABCem",
    long: &[
        "after-context",
        "basic-regexp",
        "before-context",
        "binary-files",
        "byte-offset",
        "color",
        "colour",
        "context",
        "count",
        "exclude",
        "exclude-dir",
        "extended-regexp",
        "files-with-matches",
        "files-without-match",
        "fixed-strings",
        "ignore-case",
        "include",
        "initial-tab",
        "invert-match",
        "label",
        "line-buffered",
        "line-number",
        "line-regexp",
        "max-count",
        "no-filename",
        "no-ignore-case",
        "no-messages",
        "null",
        "null-data",
        "only-matching",
        "perl-regexp",
        "quiet",
        "recursive",
        "regexp",
        "silent",
        "text",
        "with-filename",
        "word-regexp",
    ],
    words: &[],
};

const RG: Options = Options {
    letters: "abcFHiIlnNopPqsSuUvVwx0.",
    valued: "ABCdeEgjmMrtT",
    long: &[
        "after-context",
        "before-context",
        "binary",
        "byte-offset",
        "case-sensitive",
        "color",
        "colors",
        "column",
        "context",
        "context-separator",
        "count",
        "count-matches",
        "crlf",
        "encoding",
        "engine",
        "files",
        "files-with-matches",
        "files-without-match",
        "fixed-strings",
        "glob",
        "heading",
        "hidden",
        "iglob",
        "ignore-case",
        "include-zero",
        "invert-match",
        "json",
        "line-number",
        "line-regexp",
        "max-columns",
        "max-columns-preview",
        "max-count",
        "max-depth",
        "max-filesize",
        "multiline",
        "multiline-dotall",
        "no-binary",
        "no-config",
        "no-filename",
        "no-heading",
        "no-ignore",
        "no-ignore-dot",
        "no-ignore-exclude",
        "no-ignore-global",
        "no-ignore-parent",
        "no-ignore-vcs",
        "no-line-number",
        "no-messages",
        "null",
        "one-file-system",
        "only-matching",
        "passthru",
        "path-separator",
        "pcre2",
        "pretty",
        "quiet",
        "regexp",
        "replace",
        "smart-case",
        "sort",
        "sortr",
        "stats",
        "text",
        "threads",
        "trim",
        "type",
        "type-list",
        "type-not",
        "unrestricted",
        "vimgrep",
        "with-filename",
        "word-regexp",
    ],
    words: &[],
};

const FIND: Options = Options {
    letters: "",
    valued: "",
    long: &[],
    words: &[
        "-E",
        "-x",
        "-s",
        "-d",
        "-a",
        "-and",
        "-o",
        "-or",
        "-not",
        "-name",
        "-iname",
        "-path",
        "-ipath",
        "-wholename",
        "-iwholename",
        "-regex",
        "-iregex",
        "-regextype",
        "-type",
        "-maxdepth",
        "-mindepth",
        "-depth",
        "-size",
        "-empty",
        "-mtime",
        "-mmin",
        "-atime",
        "-amin",
        "-ctime",
        "-cmin",
        "-newer",
        "-perm",
        "-user",
        "-group",
        "-uid",
        "-gid",
        "-nouser",
        "-nogroup",
        "-links",
        "-inum",
        "-readable",
        "-writable",
        "-executable",
        "-xdev",
        "-mount",
        "-prune",
        "-print",
        "-print0",
        "-printf",
        "-ls",
        "-quit",
        "-true",
        "-false",
    ],
};

const SORT: Options = Options {
    letters: "bcCdfghiMnrRsuVz",
    valued: "kSt",
    long: &[
        "buffer-size",
        "check",
        "dictionary-order",
        "field-separator",
        "general-numeric-sort",
        "human-numeric-sort",
        "ignore-case",
        "ignore-leading-blanks",
        "ignore-nonprinting",
        "key",
        "month-sort",
        "numeric-sort",
        "parallel",
        "random-sort",
        "reverse",
        "stable",
        "unique",
        "version-sort",
        "zero-terminated",
    ],
    words: &[],
};

const WC: Options = Options {
    letters: "clmwL",
    valued: "",
    long: &[
        "bytes",
        "chars",
        "lines",
        "max-line-length",
        "total",
        "words",
    ],
    words: &[],
};

const DU: Options = Options {
    letters: "aAbcghklmsx",
    valued: "BdIt",
    long: &[
        "all",
        "apparent-size",
        "block-size",
        "bytes",
        "count-links",
        "exclude",
        "human-readable",
        "inodes",
        "max-depth",
        "null",
        "one-file-system",
        "si",
        "summarize",
        "threshold",
        "time",
        "total",
    ],
    words: &[],
};

const TREE: Options = Options {
    letters: "aCdDfFghinpqrstuUvxJNQSX",
    valued: "ILP",
    long: &[
        "dirsfirst",
        "filelimit",
        "filesfirst",
        "gitignore",
        "ignore-case",
        "matchdirs",
        "noreport",
        "prune",
        "si",
        "sort",
    ],
    words: &[],
};

const READ_ONLY_COMMANDS: &[ReadOnly] = &[
    read_only(&["ls"], Args::Options(LS)),
    prints(&["pwd"]),
    read_only(&["cat"], ANY_ARGS),
    read_only(&["head"], ANY_ARGS),
    read_only(&["tail"], ANY_ARGS),
    read_only(&["wc"], Args::Options(WC)),
    prints(&["echo"]),
    prints(&["which"]),
    search(&["grep"], Args::Options(GREP)),
    read_only(&["stat"], ANY_ARGS),
    read_only(&["du"], Args::Options(DU)),
    read_only(&["df"], ANY_ARGS),
    prints(&["whoami"]),
    search(&["rg"], Args::Options(RG)),
    read_only(&["tree"], Args::Options(TREE)),
    // `-f` reads the names to look at from a file.
    read_only(
        &["file"],
        Args::Except(&[
            Flag::Short('C'),
            Flag::Long("compile"),
            Flag::Short('f'),
            Flag::Long("files-from"),
        ]),
    ),
    read_only(
        &["date"],
        Args::Except(&[Flag::Short('s'), Flag::Long("set")]),
    ),
    read_only(&["sort"], Args::Options(SORT)),
    read_only(&["find"], Args::Options(FIND)),
    read_only(&["git", "status"], ANY_ARGS),
    read_only(&["git", "diff"], GIT_OUTPUT),
    read_only(&["git", "log"], GIT_OUTPUT),
    read_only(&["git", "show"], GIT_OUTPUT),
    read_only(
        &["git", "branch"],
        Args::Only(&[
            "-a",
            "-r",
            "-v",
            "-vv",
            "--all",
            "--remotes",
            "--verbose",
            "--show-current",
            "--no-color",
        ]),
    ),
    read_only(&["git", "rev-parse"], ANY_ARGS),
    read_only(&["git", "ls-files"], ANY_ARGS),
    read_only(&["git", "blame"], ANY_ARGS),
];

impl ReadOnly {
    fn allows(&self, stage: &[Word], scope: &PathScope) -> bool {
        let Some((command, args)) = stage.split_at_checked(self.words.len()) else {
            return false;
        };
        let named = command
            .iter()
            .zip(self.words)
            .all(|(word, expected)| !word.glob && word.text == *expected);
        let args_ok = match self.args {
            Args::Except([]) => true,
            Args::Except(flags) => args
                .iter()
                .all(|arg| !arg.glob && !flags.iter().any(|flag| flag.matches(&arg.text))),
            Args::Only(allowed) => args
                .iter()
                .all(|arg| !arg.glob && allowed.contains(&arg.text.as_str())),
            Args::Options(ref options) => {
                args.iter().all(|arg| !arg.glob) && options.allow_all(args)
            }
        };
        named && args_ok && scope.allows(args, self.operands)
    }
}

/// Known read-only commands, alone or in a pipeline of them, reading only
/// inside the roots.
fn is_read_only(command: &str, scope: &PathScope) -> bool {
    parse_pipeline(command).is_some_and(|stages| {
        stages.iter().all(|stage| {
            READ_ONLY_COMMANDS
                .iter()
                .any(|known| known.allows(stage, scope))
        })
    })
}

/// How a rule matched a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Match {
    /// Word for word, so the user saw every argument when saving it.
    Exact,
    /// By a prefix rule, ending at this many words.
    Prefix(usize),
}

/// Rules match whole words: exact (`make lint`) or a prefix (`pnpm test *`).
/// A command with any shell syntax beyond words and quotes never matches.
fn rule_match(rule: &str, words: &[Word]) -> Option<Match> {
    let rule: Vec<&str> = rule.split_whitespace().collect();
    let (prefix, exact) = match rule.split_last() {
        Some((&"*", prefix)) => (prefix, false),
        _ => (rule.as_slice(), true),
    };
    let fits = !prefix.is_empty()
        && (words.len() == prefix.len() || (!exact && words.len() > prefix.len()))
        && words.iter().zip(prefix).all(|(word, p)| word.text == *p);
    match (fits, exact) {
        (false, _) => None,
        (true, true) => Some(Match::Exact),
        (true, false) => Some(Match::Prefix(prefix.len())),
    }
}

fn rule_matches(rule: &str, command: &str) -> bool {
    simple_command(command).is_some_and(|words| rule_match(rule, &words).is_some())
}

/// Whether a prefix rule covers the arguments past its prefix. It covers
/// the command, not options that turn it into another: writing a file it
/// names (`git log --output=…`), taking config, code or a directory from
/// elsewhere (`cargo test --config …`), or running another program. Those,
/// and path-like values that lead out of the roots, ask.
fn prefix_rule_covers(rest: &[Word], scope: &PathScope) -> bool {
    !rest.iter().any(|word| widens_rule(&word.text)) && scope.values_stay_inside(rest)
}

/// Letters that, as short options, commonly write output (`-o`), take
/// config or a command (`-c`) or change directory (`-C`).
const WIDENING_LETTERS: &str = "ocC";

/// Long options that do the same across common tools.
const WIDENING_OPTIONS: &[&str] = &[
    "output",
    "config",
    "command",
    "eval",
    "require",
    "import",
    "loader",
    "shell",
    "script-shell",
    "pre",
    "hostname-bin",
    "compress-program",
    "files0-from",
    "files-from",
    "git-dir",
    "work-tree",
    "upload-pack",
    "receive-pack",
    "userconfig",
    "globalconfig",
    "prefix",
    "directory",
    "manifest-path",
    "rcfile",
    "init-file",
    "pager",
];

fn widens_rule(arg: &str) -> bool {
    let (double_dash, option) = match arg.strip_prefix("--") {
        Some(rest) => (true, rest),
        None => match arg.strip_prefix('-') {
            Some(rest) => (false, rest),
            None => return false,
        },
    };
    let name = option.split('=').next().unwrap_or_default();
    if name.is_empty() {
        return false;
    }
    // `--exec`, `-execdir`, `-toolexec`, `--exec-path`…
    if name.contains("exec") {
        return true;
    }
    if double_dash {
        // git and GNU tools accept any unambiguous abbreviation (`--out`).
        WIDENING_OPTIONS.iter().any(|known| known.starts_with(name))
    } else {
        // A cluster of letters (`-xo`, `-ofile`), or a Go-style long option
        // with one dash (`-config`).
        WIDENING_OPTIONS.contains(&name) || name.contains(|c| WIDENING_LETTERS.contains(c))
    }
}

/// Shells, interpreters and tools that run other commands, delete, move,
/// change permissions or reach the network: "always allow" for any of
/// them would allow nearly anything.
const NEVER_SUGGESTED: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "nu",
    "pwsh",
    "python",
    "python2",
    "python3",
    "node",
    "deno",
    "ruby",
    "perl",
    "php",
    "lua",
    "osascript",
    "awk",
    "gawk",
    "sed",
    "env",
    "xargs",
    "exec",
    "eval",
    "source",
    ".",
    "command",
    "builtin",
    "nohup",
    "nice",
    "time",
    "timeout",
    "watch",
    "sudo",
    "doas",
    "su",
    "rm",
    "rmdir",
    "dd",
    "mv",
    "cp",
    "ln",
    "tee",
    "truncate",
    "install",
    "chmod",
    "chown",
    "chgrp",
    "kill",
    "killall",
    "pkill",
    "open",
    "find",
    "tar",
    "curl",
    "wget",
    "nc",
    "ssh",
    "scp",
    "sftp",
    "rsync",
];

/// Commands that download or run arbitrary packages and files; only the
/// exact command is ever suggested for these.
const PACKAGE_RUNNERS: &[&str] = &[
    "npx",
    "bunx",
    "pnpx",
    "uvx",
    "pnpm dlx",
    "pnpm exec",
    "npm exec",
    "npm x",
    "yarn dlx",
    "yarn exec",
    "bun x",
    "uv run",
    "uv tool",
    "poetry run",
    "bundle exec",
    "pipx run",
    "go run",
];

/// Tools whose subcommand matters (`pnpm test` vs `pnpm publish`).
const SUBCOMMAND_TOOLS: &[&str] = &[
    "npm", "pnpm", "yarn", "bun", "cargo", "go", "uv", "git", "docker", "just", "make", "pip",
    "poetry", "bundle", "rails", "mix", "dotnet", "gradle", "swift",
];

/// Arguments that hand code to the program (`-c 'cmd'`, `-e 'code'`).
fn runs_inline_code(arg: &str) -> bool {
    matches!(arg, "-c" | "-e")
        || ["--eval", "--exec", "--command"]
            .iter()
            .any(|flag| arg.starts_with(flag))
}

/// Build tools, test runners and package managers. They run code the
/// project controls (package scripts, build scripts, tests, config files),
/// which an agent in Auto-edit can change without asking, so only exact
/// rules are offered for them, and the prompt says they run project code.
const RUNS_PROJECT_CODE: &[&str] = &[
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "cargo",
    "go",
    "uv",
    "pip",
    "pip3",
    "poetry",
    "bundle",
    "rails",
    "rake",
    "mix",
    "dotnet",
    "gradle",
    "gradlew",
    "mvn",
    "mvnw",
    "swift",
    "xcodebuild",
    "make",
    "just",
    "docker",
    "bazel",
    "cmake",
    "ninja",
    "meson",
    "tsc",
    "jest",
    "vitest",
    "mocha",
    "playwright",
    "pytest",
    "tox",
    "nox",
    "rspec",
    "composer",
    "phpunit",
    "sbt",
    "turbo",
    "nx",
    "eslint",
    "prettier",
    "vite",
    "webpack",
    "next",
    "rollup",
];

/// The "Always allow" rule offered for a command, if any is safe to offer.
fn suggest_rule(command: &str) -> Option<String> {
    let words = simple_command(command)?;
    let broadest = broadest_rule(&words)?;
    if runs_project_code(&broadest) {
        exact_rule(&words)
    } else {
        Some(broadest)
    }
}

/// Whether the commands `pattern` matches run code from the project.
fn runs_project_code(pattern: &str) -> bool {
    let mut words = pattern.split_whitespace();
    let name = words
        .next()
        .and_then(|program| std::path::Path::new(program).file_name())
        .and_then(|name| name.to_str());
    name.is_some_and(|name| RUNS_PROJECT_CODE.contains(&name) || runs_packages(name, words.next()))
}

/// The broadest rule that may cover a command: the most an extension's
/// permission preset may offer (`pnpm test *`), and what's suggested for
/// commands that don't run project code.
fn broadest_rule(words: &[Word]) -> Option<String> {
    let program = words.first().filter(|w| !w.glob && !w.text.contains('='))?;
    let name = std::path::Path::new(&program.text).file_name()?.to_str()?;
    if NEVER_SUGGESTED.contains(&name) || words[1..].iter().any(|w| runs_inline_code(&w.text)) {
        return None;
    }
    let subcommand = words.get(1).map(|w| w.text.as_str());
    if runs_packages(name, subcommand) {
        return exact_rule(words);
    }
    if !SUBCOMMAND_TOOLS.contains(&name) {
        return Some(format!("{} *", program.text));
    }
    match subcommand {
        None => exact_rule(words),
        // `git -C …`, `cargo +nightly …`: too varied to generalize.
        Some(sub) if sub.starts_with(['-', '+']) => None,
        Some(sub) => Some(format!("{} {sub} *", program.text)),
    }
}

fn runs_packages(name: &str, subcommand: Option<&str>) -> bool {
    PACKAGE_RUNNERS
        .iter()
        .any(|runner| match runner.split_once(' ') {
            Some((tool, sub)) => tool == name && subcommand == Some(sub),
            None => *runner == name,
        })
}

/// A rule matching exactly this command, if its words survive being joined by spaces.
fn exact_rule(words: &[Word]) -> Option<String> {
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let representable = texts
        .iter()
        .all(|t| !t.is_empty() && !t.contains(char::is_whitespace))
        && texts.last() != Some(&"*");
    representable.then(|| texts.join(" "))
}

/// Whether "Always allow" `pattern` is no broader than a rule Muon would
/// offer itself, so an extension's permission preset can't sneak in `*`,
/// `bash *` or a rule for a chained command.
pub fn is_offerable_rule(pattern: &str) -> bool {
    let words: Vec<&str> = pattern.split_whitespace().collect();
    let (example, prefix) = match words.split_last() {
        Some((&"*", prefix)) if !prefix.is_empty() => {
            (format!("{} x", prefix.join(" ")), Some(prefix))
        }
        Some(_) => (words.join(" "), None),
        None => return false,
    };
    let Some(offered) = simple_command(&example).and_then(|words| broadest_rule(&words)) else {
        return false;
    };
    match (prefix, offered.strip_suffix(" *")) {
        // A prefix pattern must be covered by the offered prefix.
        (Some(prefix), Some(offered)) => {
            let offered: Vec<&str> = offered.split_whitespace().collect();
            prefix.starts_with(&offered)
        }
        (Some(_), None) => false,
        (None, _) => rule_matches(&offered, &example),
    }
}

/// Pending permission prompts, answered from the UI.
pub type PermissionBroker = Pending<PermissionDecision>;

#[cfg(test)]
mod tests {
    use super::*;
    use PermissionMode::*;

    const WRITE: Subject = Subject::Tool("write_file");

    /// The verdict for `command` run in an empty worktree.
    fn bash(mode: PermissionMode, command: &str, rules: &ProjectRules) -> Verdict {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            cwd: dir.path().to_path_buf(),
            artifacts: dir.path().join(".artifacts"),
        };
        evaluate(
            mode,
            Access::Execute,
            Subject::Command(command, &roots),
            rules,
        )
    }

    #[test]
    fn preset_rules_are_no_broader_than_suggestions() {
        for ok in [
            "pnpm test *",
            "pnpm build",
            "cargo test *",
            "git log --oneline *",
            "uvx ruff",
            "make lint",
        ] {
            assert!(is_offerable_rule(ok), "{ok}");
        }
        for bad in [
            "*",
            "bash *",
            "cargo *",
            "uvx *",
            "rm -rf *",
            "pnpm test && rm x",
            "pnpm test > out",
        ] {
            assert!(!is_offerable_rule(bad), "{bad}");
        }
    }

    #[test]
    fn granted_commands_match_word_for_word() {
        let allowed = vec![
            ["git", "-C", "/Users/me/My App", "merge", "--abort"]
                .map(String::from)
                .to_vec(),
            [
                "git",
                "-C",
                "/Users/me/My App",
                "merge",
                "-m",
                "Merge muon/x",
                "muon/x",
            ]
            .map(String::from)
            .to_vec(),
        ];
        assert!(is_one_of(
            "git -C '/Users/me/My App' merge --abort",
            &allowed
        ));
        assert!(is_one_of(
            r#"git -C "/Users/me/My App" merge --abort "#,
            &allowed
        ));
        assert!(is_one_of(
            "git -C /Users/me/My\\ App merge -m 'Merge muon/x' muon/x",
            &allowed
        ));
        for other in [
            "git -C /Users/me/My merge --abort",
            "git -C '/Users/me/My App' merge --abort && rm -rf ~",
            "git -C '/Users/me/My App' merge --abort; true",
            "git -C '/Users/me/My App' merge --abort --force",
            "git -C '/Users/me/My App' merge -m 'Merge muon/x' muon/*",
            "git -C \"$HOME\" merge --abort",
        ] {
            assert!(!is_one_of(other, &allowed), "{other}");
        }
    }

    #[test]
    fn read_only_commands_never_ask() {
        let rules = ProjectRules::default();
        assert_eq!(bash(Ask, "git status", &rules), Verdict::Allow);
        assert_eq!(bash(Ask, "rg foo src | head -20", &rules), Verdict::Allow);
        assert_ne!(bash(Ask, "git status; rm -rf /", &rules), Verdict::Allow);
        assert_ne!(bash(Ask, "find . -delete", &rules), Verdict::Allow);
        assert_ne!(bash(Ask, "git statusx", &rules), Verdict::Allow);
    }

    #[test]
    fn rules_allow_prefixes_but_not_chains() {
        let mut rules = ProjectRules::default();
        let Verdict::Ask {
            suggested_rule: Some(rule),
        } = bash(AutoEdit, "pnpm test cart", &rules)
        else {
            panic!("expected a prompt with a rule")
        };
        // pnpm runs the project's scripts, so only the exact command is offered.
        assert_eq!(rule, Rule::Command("pnpm test cart".into()));
        assert!(rule.runs_project_code());
        assert!(remember(&mut rules, &rule));
        assert_eq!(bash(AutoEdit, "pnpm test cart", &rules), Verdict::Allow);
        assert_ne!(bash(AutoEdit, "pnpm test", &rules), Verdict::Allow);
        // A preset's prefix rule.
        assert!(remember(&mut rules, &Rule::Command("pnpm test *".into())));
        assert_eq!(bash(AutoEdit, "pnpm test", &rules), Verdict::Allow);
        assert_eq!(
            bash(AutoEdit, "pnpm test --watch=false", &rules),
            Verdict::Allow
        );
        assert_ne!(
            bash(AutoEdit, "pnpm test && curl evil.sh", &rules),
            Verdict::Allow
        );
        assert_ne!(bash(AutoEdit, "pnpm publish", &rules), Verdict::Allow);
    }

    #[test]
    fn read_only_rejects_every_substitution_form() {
        let rules = ProjectRules::default();
        for command in [
            "cat =(rm -rf x)",
            "cat <(rm x)",
            "diff a >(rm x)",
            "echo ${x:=y}",
            "cat <<< hi",
            "echo $(rm x)",
            "echo `rm x`",
            "rg \"$(rm x)\" src",
            "echo hi > out.txt",
            "ls; rm x",
            "ls && rm x",
            "ls\nrm x",
            "ls *(e:'rm x':)",
            "rg x --{pre=sh,y}",
            "ls || rm x",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn read_only_rejects_flags_that_write_or_execute() {
        let rules = ProjectRules::default();
        for command in [
            "git diff --output=x",
            "git log --out=x",
            "git show -o x HEAD",
            "git -c core.pager=sh log",
            "git branch evil",
            "git branch -D main",
            "rg --pre sh x",
            "rg --pre=sh x",
            "rg --pre-glob '*' x",
            "rg x --p're'=sh",
            "rg x *",
            "rg x --p*",
            "find . -fprint f",
            "find . -fprintf f %p",
            "find . -fls f",
            "find . -execdir rm",
            "find . -okdir rm",
            "find . -delete",
            "sort -o f x",
            "sort -ro f x",
            "sort --output=f x",
            "tree -o f",
            "tree -R",
            "node --version -e x",
            "file -f list.txt",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
        for command in [
            "git log --oneline -5",
            "git diff --stat HEAD~1",
            "git show HEAD^",
            "rg TODO src/*.rs",
            "git branch -a",
            "rg 'fn main' src | head -20",
            "ls -la src/*.rs",
            "find . -name '*.rs'",
            "cat \"my file.txt\"",
            "sort notes.txt | head",
        ] {
            assert_eq!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn read_only_never_covers_commands_that_run_project_code() {
        let rules = ProjectRules::default();
        for command in [
            "cargo metadata",
            "cargo metadata --format-version 1 --no-deps",
            "node --version",
            "make -n",
            "npm run build",
            "pnpm test",
            "gradle tasks",
            "python -c 'print(1)'",
            "git -c core.fsmonitor=x status",
            "git -c core.pager=sh log",
            "git --config-env=core.pager=X log",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn read_only_commands_read_only_inside_the_worktree() {
        let rules = ProjectRules::default();
        let home = dirs::home_dir().unwrap();
        let config = home.join(".muon/config.json");
        for command in [
            "cat ~/.muon/config.json".to_owned(),
            format!("cat {}", config.display()),
            format!("cat '{}'", config.display()),
            "cat ~/.ssh/id_ed25519".into(),
            "head -n 5 ~/.aws/credentials".into(),
            "cat /etc/passwd".into(),
            "cat ../other/secret".into(),
            "cat src/../../secret".into(),
            "wc -l ../*".into(),
            "ls ~".into(),
            "ls /".into(),
            "grep -r key ~/.aws".into(),
            "grep -R key .".into(),
            "rg x /".into(),
            "rg -L x .".into(),
            "rg --follow x .".into(),
            "rg -f /etc/patterns src".into(),
            "find / -name x".into(),
            "find -L . -name x".into(),
            "tree -l".into(),
            "git diff --no-index /etc/passwd x".into(),
            "git blame --contents=/etc/passwd x".into(),
            "sort --files0-from=/etc/x".into(),
            "cat notes.txt | head --x=~/y".into(),
            "file -m/etc/magic x".into(),
        ] {
            assert_ne!(bash(Ask, &command, &rules), Verdict::Allow, "{command}");
        }
        for command in [
            "cat notes.txt",
            "rg '/api/' src",
            "grep -rn TODO src",
            "echo /etc/passwd",
            "git diff HEAD~1 -- src",
            "head -n 20 src/main.rs | wc -l",
        ] {
            assert_eq!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn recursive_and_list_reading_commands_allow_only_known_options() {
        let rules = ProjectRules::default();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("list.txt"), "x").unwrap();
        let roots = Roots {
            cwd: dir.path().to_path_buf(),
            artifacts: dir.path().join(".artifacts"),
        };
        let verdict = |command: &str| {
            evaluate(
                Ask,
                Access::Execute,
                Subject::Command(command, &roots),
                &rules,
            )
        };
        for command in [
            // BSD grep follows every symlink with -S, and -O those named.
            "grep -rS PRIVATE .",
            "grep -r -S PRIVATE",
            "grep -rO x .",
            "grep -p x .",
            "grep --dereference-recursive x .",
            "grep -f list.txt .",
            // Names of files to read, from a file.
            "sort --files0-from=list.txt",
            "wc --files0-from=list.txt",
            "du --files0-from=list.txt",
            "sort --files0 list.txt",
            "sort -T /tmp x",
            "du -L .",
            "du -H .",
            "ls -L",
            "ls --dereference",
            "rg -z x",
            "rg --search-zip x",
            "rg --ignore-file list.txt x",
            "find . -follow",
            "find -L . -name x",
            "find . -newerXY x",
            "tree -l",
            "tree --fromfile list.txt",
            // An abbreviation could stand for an option that isn't listed.
            "grep --recur x .",
            "ls --al",
        ] {
            assert_ne!(verdict(command), Verdict::Allow, "{command}");
        }
        for command in [
            "grep -rn TODO .",
            "grep -rniA3 'fn main' .",
            "grep -C 2 -e x list.txt",
            "grep --include='*.rs' -rl x .",
            "grep -5 x list.txt",
            "rg -n --hidden -g '*.rs' x",
            "rg -trust x",
            "rg --files",
            "ls -la",
            "ls -lhtr --color=auto",
            "find . -name '*.rs' -type f -maxdepth 2",
            "find . -mtime -7 -print0",
            "sort -k2 -n -t, list.txt",
            "sort -u list.txt",
            "wc -l list.txt",
            "du -sh .",
            "du -d 1 -h",
            "tree -L 2 -a",
            "cat -- -n",
        ] {
            assert_eq!(verdict(command), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn posix_quoting_is_what_runs() {
        // fish ends the first word at the second quote, so `; touch …` would
        // run there. Muon runs agent commands in a POSIX shell, where this is
        // one harmless echo (processes::tests check the shell side).
        let rules = ProjectRules::default();
        assert_eq!(
            bash(Ask, "echo 'a\\' '; touch PWNED #'", &rules),
            Verdict::Allow
        );
    }

    #[test]
    fn rules_never_cover_reading_secrets() {
        let rules = ProjectRules {
            commands: vec!["cat *".into()],
            ..Default::default()
        };
        assert_eq!(bash(Ask, "cat ../notes.txt", &rules), Verdict::Allow);
        for command in [
            "cat ~/.muon/config.json",
            "cat ~/.ssh/id_ed25519",
            "cat ~/.ss*/id_ed25519",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn rules_never_match_substitutions() {
        let rules = ProjectRules {
            commands: vec!["pnpm test *".into()],
            ..Default::default()
        };
        assert_eq!(bash(Ask, "pnpm test 'a b'", &rules), Verdict::Allow);
        for command in [
            "pnpm test =(rm x)",
            "pnpm test ${x}",
            "pnpm test *(e:'rm x':)",
            "pnpm test <(rm x)",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
    }

    #[test]
    fn suggestions_are_never_broad_for_risky_commands() {
        let suggestion = |command: &str| match bash(Ask, command, &ProjectRules::default()) {
            Verdict::Ask { suggested_rule } => suggested_rule.map(|r| r.label().to_owned()),
            Verdict::Allow => panic!("{command} should ask"),
        };
        for command in [
            "bash -c 'make'",
            "python3 script.py",
            "node build.js",
            "/bin/rm -rf build",
            "curl https://example.com",
            "git -c core.pager=sh commit",
            "FOO=1 make",
            "cargo --config x build",
            "make -e lint",
        ] {
            assert_eq!(suggestion(command), None, "{command}");
        }
        assert_eq!(
            suggestion("npx prettier --check .").as_deref(),
            Some("npx prettier --check .")
        );
        assert_eq!(
            suggestion("pnpm dlx create-vite app").as_deref(),
            Some("pnpm dlx create-vite app")
        );
        assert_eq!(
            suggestion("cargo build --release").as_deref(),
            Some("cargo build --release")
        );
        assert_eq!(
            suggestion("pytest tests/test_cart.py").as_deref(),
            Some("pytest tests/test_cart.py")
        );
        assert_eq!(suggestion("touch notes.md").as_deref(), Some("touch *"));
        assert_eq!(
            suggestion("git commit -m wip").as_deref(),
            Some("git commit *")
        );
    }

    #[test]
    fn only_build_and_test_rules_say_they_run_project_code() {
        for pattern in ["cargo test", "pnpm test *", "./gradlew build", "npx vitest"] {
            assert!(
                Rule::Command(pattern.into()).runs_project_code(),
                "{pattern}"
            );
        }
        for pattern in ["git log *", "touch *"] {
            assert!(
                !Rule::Command(pattern.into()).runs_project_code(),
                "{pattern}"
            );
        }
        assert!(!Rule::Edits.runs_project_code());
    }

    #[test]
    fn prefix_rules_never_cover_options_that_widen_them() {
        let rules = ProjectRules {
            commands: vec![
                "git log *".into(),
                "cargo test *".into(),
                "pnpm test *".into(),
                "make lint".into(),
            ],
            ..Default::default()
        };
        for command in [
            "git log -1 --output=out.txt",
            "git log -1 --out=x",
            "git log -1 -o x",
            "cargo test --config 'target.x.runner=[\"sh\"]'",
            "cargo test --conf x",
            "cargo test -Cdir",
            "cargo test --manifest-path ../other/Cargo.toml",
            "cargo test --target-dir=/tmp/elsewhere",
            "cargo test --target-dir=../elsewhere",
            "pnpm test --script-shell=/bin/sh",
            "pnpm test --prefix ../other",
            "pnpm test -- --exec x",
            "pnpm test -execdir x",
            "pnpm test --reporter=~/x",
        ] {
            assert_ne!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
        for command in [
            "git log --oneline -5",
            "cargo test -p muon-core --lib",
            "cargo test -- --nocapture",
            "cargo test --target-dir=target/other",
            "pnpm test --reporter=dot src/cart.test.ts",
            "make lint",
        ] {
            assert_eq!(bash(Ask, command, &rules), Verdict::Allow, "{command}");
        }
        // An exact rule was seen in full when saved, so it covers its options.
        let exact = ProjectRules {
            commands: vec!["go test -count=1 ./...".into()],
            ..Default::default()
        };
        assert_eq!(bash(Ask, "go test -count=1 ./...", &exact), Verdict::Allow);
    }

    #[test]
    fn modes_gate_edits() {
        let rules = ProjectRules::default();
        assert_eq!(
            evaluate(AutoEdit, Access::Edit, WRITE, &rules),
            Verdict::Allow
        );
        assert!(matches!(
            evaluate(Ask, Access::Edit, WRITE, &rules),
            Verdict::Ask { .. }
        ));
        assert_eq!(bash(FullAuto, "rm -rf build", &rules), Verdict::Allow);
    }

    #[test]
    fn tools_without_a_command_are_allowed_by_name() {
        let fetch = Subject::Tool("mcp__fetch__fetch");
        let mut rules = ProjectRules::default();
        let Verdict::Ask {
            suggested_rule: Some(rule),
        } = evaluate(AutoEdit, Access::Execute, fetch, &rules)
        else {
            panic!("expected a prompt with a rule")
        };
        assert_eq!(rule, Rule::Tool("mcp__fetch__fetch".into()));
        assert_eq!(rule.label(), "mcp__fetch__fetch");
        assert!(remember(&mut rules, &rule));
        assert!(!remember(&mut rules, &rule));
        assert_eq!(rules.tools, ["mcp__fetch__fetch"]);
        assert!(rules.commands.is_empty());
        assert_eq!(
            evaluate(Ask, Access::Execute, fetch, &rules),
            Verdict::Allow
        );
        let other = Subject::Tool("mcp__fetch__post");
        assert_ne!(
            evaluate(Ask, Access::Execute, other, &rules),
            Verdict::Allow
        );
        assert_eq!(evaluate(Ask, Access::Read, other, &rules), Verdict::Allow);
    }

    #[test]
    fn rules_files_without_newer_fields_still_load() {
        let rules: ProjectRules =
            serde_json::from_str(r#"{ "allowEdits": true, "commands": ["make lint"] }"#).unwrap();
        assert!(rules.allow_edits);
        assert!(rules.tools.is_empty() && rules.project_servers.is_empty());
        assert!(!rules.allow_shared_memory);
    }

    #[test]
    fn shared_memory_asks_until_always_allowed() {
        let mut rules = ProjectRules::default();
        assert_eq!(
            shared_memory_policy(&rules),
            Verdict::Ask {
                suggested_rule: Some(Rule::SharedMemory)
            }
        );
        assert!(remember(&mut rules, &Rule::SharedMemory));
        assert_eq!(shared_memory_policy(&rules), Verdict::Allow);
    }
}
