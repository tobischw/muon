//! Finding the files an external agent would be sent (docs/external-agents.md
//! §8): paths the user wrote or attached, and globs an agent asked for. Size
//! and type limits apply, and secrets are flagged, before anyone is asked.
//! Also saves the files an agent sends back as thread artifacts.

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use ignore::gitignore::Gitignore;

use super::a2a::{InFile, OutFile};
use super::share;
use crate::attachments;
use crate::protocol::{ARTIFACT_PREFIX, ReceivedFile, SkippedFile};
use crate::tools::Roots;

/// The largest file sent; most source files are far smaller.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// The most bytes of files in one message, before base64.
pub const MAX_MESSAGE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_FILES: usize = 40;
/// Paths picked up from one message's text.
const MAX_TEXT_PATHS: usize = 20;
/// Entries a glob may walk past, so `**` in a huge tree stays quick.
const MAX_WALKED: usize = 50_000;
/// The most an agent's reply may save, in all.
const MAX_RECEIVED_BYTES: usize = 25 * 1024 * 1024;
/// Where an agent's files go inside the thread's artifacts.
const RECEIVED_FOLDER: &str = "external";

/// The reason for a requested path that matched no file.
pub const NO_MATCH: &str = "no such file";
/// The reason for a path `.gitignore` leaves out.
const IGNORED: &str = "ignored by .gitignore";

/// A file that may be sent: worktree-relative (or `artifact:`) path and contents.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: String,
    pub secret: bool,
    media_type: &'static str,
    content: Vec<u8>,
}

impl Candidate {
    pub fn bytes(&self) -> u64 {
        self.content.len() as u64
    }

    pub fn media_type(&self) -> &'static str {
        self.media_type
    }

    pub fn into_part(self) -> OutFile {
        OutFile {
            path: self.path,
            media_type: self.media_type,
            bytes: self.content,
        }
    }
}

#[derive(Debug, Default)]
pub struct Found {
    pub files: Vec<Candidate>,
    /// Requested paths that won't be sent, and why.
    pub skipped: Vec<SkippedFile>,
}

impl Found {
    fn skip(&mut self, path: &str, reason: impl Into<String>) {
        self.skipped.push(SkippedFile {
            path: path.to_owned(),
            reason: reason.into(),
        });
    }
}

/// Files that are almost never meant to leave the machine: the guardrails
/// extension's protected files (`muon.guardrails/hooks/guard.mjs`), other key
/// and credential files, and its `extraProtectedPaths` setting. Matched
/// ignoring case, as macOS's file system does: `.ENV` is `.env`.
pub struct Secrets {
    extra_paths: GlobSet,
    extra_names: GlobSet,
}

impl Secrets {
    /// `extra`: one glob per line. With a `/` it matches the whole path,
    /// without one the file name (as in guardrails).
    pub fn new(extra: &str) -> Self {
        let (mut paths, mut names) = (GlobSetBuilder::new(), GlobSetBuilder::new());
        for line in extra.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let glob = GlobBuilder::new(line)
                .literal_separator(true)
                .case_insensitive(true)
                .build();
            let Ok(glob) = glob else {
                continue;
            };
            if line.contains('/') {
                paths.add(glob);
            } else {
                names.add(glob);
            }
        }
        Self {
            extra_paths: paths.build().unwrap_or_else(|_| GlobSet::empty()),
            extra_names: names.build().unwrap_or_else(|_| GlobSet::empty()),
        }
    }

    pub fn matches(&self, path: &str) -> bool {
        let path = path.strip_prefix(ARTIFACT_PREFIX).unwrap_or(path);
        let path = &path.to_lowercase();
        let name = path.rsplit('/').next().unwrap_or(path);
        let env_file = (name == ".env" || name.starts_with(".env."))
            && !matches!(name, ".env.example" | ".env.sample" | ".env.template");
        env_file
            || [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore"]
                .iter()
                .any(|ext| name.ends_with(ext))
            || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
                .iter()
                .any(|key| name.starts_with(key))
            || name.starts_with("secrets.")
            || matches!(
                name,
                "credentials.json" | ".npmrc" | ".netrc" | ".pypirc" | ".git-credentials"
            )
            || path == ".aws/credentials"
            || path.ends_with("/.aws/credentials")
            || path
                .split('/')
                .any(|part| part == ".ssh" || part == ".gnupg")
            || self.extra_paths.is_match(path)
            || self.extra_names.is_match(name)
    }
}

/// The files `patterns` name: paths and globs in the worktree, or `artifact:`
/// paths and globs in the thread's artifacts.
pub fn find(roots: &Roots, patterns: &[String], secrets: &Secrets) -> Found {
    let mut found = Found::default();
    let mut total = 0;
    for pattern in patterns {
        let pattern = pattern.trim().trim_start_matches("./");
        if pattern.is_empty() {
            continue;
        }
        let matches = if is_glob(pattern) {
            glob(roots, pattern, &mut found)
        } else {
            exact(roots, pattern).map(|file| vec![file])
        };
        match matches {
            Err(reason) => found.skip(pattern, reason),
            Ok(files) if files.is_empty() => found.skip(pattern, NO_MATCH),
            Ok(files) => {
                for (path, absolute) in files {
                    add(&mut found, path, &absolute, secrets, &mut total);
                }
            }
        }
    }
    found
}

fn add(found: &mut Found, path: String, absolute: &Path, secrets: &Secrets, total: &mut u64) {
    if found.files.iter().any(|f| f.path == path) {
        return;
    }
    if found.files.len() >= MAX_FILES {
        return found.skip(&path, format!("over {MAX_FILES} files in one message"));
    }
    let size = absolute.metadata().map(|m| m.len()).unwrap_or(0);
    if size > MAX_FILE_BYTES {
        return found.skip(&path, format!("over {} MB", MAX_FILE_BYTES >> 20));
    }
    if *total + size > MAX_MESSAGE_BYTES {
        let limit = MAX_MESSAGE_BYTES >> 20;
        return found.skip(&path, format!("over the {limit} MB limit for one message"));
    }
    let Ok(content) = std::fs::read(absolute) else {
        return found.skip(&path, "couldn't be read");
    };
    let (media_type, text) = match kind(&path, &content) {
        Some(kind) => kind,
        None => return found.skip(&path, "binary; only text, images and PDFs are sent"),
    };
    *total += content.len() as u64;
    found.files.push(Candidate {
        secret: secrets.matches(&path) || text.is_some_and(share::has_secret),
        path,
        media_type,
        content,
    });
}

/// The media type it's sent as, and the text when it's text.
fn kind<'a>(path: &str, content: &'a [u8]) -> Option<(&'static str, Option<&'a str>)> {
    if let Some(image) = attachments::image_media_type(content) {
        return Some((image, None));
    }
    if content.starts_with(b"%PDF-") {
        return Some(("application/pdf", None));
    }
    let text = std::str::from_utf8(content)
        .ok()
        .filter(|t| !t.contains('\0'))?;
    let extension = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let media_type = match extension.as_deref() {
        Some("md" | "markdown") => "text/markdown",
        Some("json") => "application/json",
        _ => "text/plain",
    };
    Some((media_type, Some(text)))
}

fn is_glob(pattern: &str) -> bool {
    pattern.contains(['*', '?', '['])
}

/// One file by path, confined to the worktree or the artifacts.
fn exact(roots: &Roots, raw: &str) -> Result<(String, PathBuf), String> {
    let absolute = roots.resolve(raw).map_err(|e| {
        if e.contains("outside") {
            "outside the worktree".to_owned()
        } else {
            NO_MATCH.to_owned()
        }
    })?;
    if absolute.is_dir() {
        return Err(format!(
            "a folder; ask for {}/** instead",
            raw.trim_end_matches('/')
        ));
    }
    if !absolute.is_file() {
        return Err(NO_MATCH.into());
    }
    let path = roots.display(&absolute).replace('\\', "/");
    if path.split('/').any(is_git_dir) {
        return Err("inside .git".into());
    }
    if !path.starts_with(ARTIFACT_PREFIX) && is_ignored(&roots.cwd, &path) {
        return Err(IGNORED.into());
    }
    Ok((path, absolute))
}

/// `.git` in any case: on a case-insensitive disk, `.GIT/config` is `.git/config`.
fn is_git_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git")
}

/// Whether the worktree's `.gitignore` files (and `.git/info/exclude`)
/// ignore `path`, as they leave it out of a glob's walk. The deepest file
/// with a say wins, so a nested `!keep.txt` re-includes.
fn is_ignored(root: &Path, path: &str) -> bool {
    let absolute = root.join(path);
    let mut ignored = false;
    let mut check = |file: PathBuf| {
        if !file.is_file() {
            return;
        }
        let (rules, _) = Gitignore::new(&file);
        let found = rules.matched_path_or_any_parents(&absolute, false);
        if found.is_ignore() {
            ignored = true;
        } else if found.is_whitelist() {
            ignored = false;
        }
    };
    check(root.join(".git/info/exclude"));
    let mut dir = root.to_path_buf();
    check(dir.join(".gitignore"));
    let folders: Vec<&str> = path.split('/').collect();
    for folder in &folders[..folders.len().saturating_sub(1)] {
        dir.push(folder);
        check(dir.join(".gitignore"));
    }
    ignored
}

/// The files a glob matches, in path order. Ignored files (`.gitignore`) and
/// `.git` are left out; past [`MAX_FILES`] matches, the rest are noted.
fn glob(roots: &Roots, pattern: &str, found: &mut Found) -> Result<Vec<(String, PathBuf)>, String> {
    let (base, prefix, inner) = match pattern.strip_prefix(ARTIFACT_PREFIX) {
        Some(rest) => (
            &roots.artifacts,
            ARTIFACT_PREFIX,
            rest.trim_start_matches('/'),
        ),
        None => (&roots.cwd, "", pattern),
    };
    if inner.starts_with('/') || inner.split('/').any(|part| part == "..") {
        return Err("outside the worktree".into());
    }
    let matcher = GlobBuilder::new(inner)
        .literal_separator(true)
        .build()
        .map_err(|_| "not a valid glob".to_owned())?
        .compile_matcher();
    let Ok(root) = base.canonicalize() else {
        return Ok(Vec::new());
    };
    let walk = WalkBuilder::new(&root)
        .hidden(false)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|entry| !entry.file_name().to_str().is_some_and(is_git_dir))
        .build();
    let mut matches = Vec::new();
    let mut more = 0;
    for entry in walk.flatten().take(MAX_WALKED) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&root) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if !matcher.is_match(&relative) {
            continue;
        }
        if matches.len() == MAX_FILES {
            more += 1;
            continue;
        }
        // Confined like a single path: symlinks out of the tree are refused.
        match exact(roots, &format!("{prefix}{relative}")) {
            Ok(file) => matches.push(file),
            Err(reason) => found.skip(&format!("{prefix}{relative}"), reason),
        }
    }
    if more > 0 {
        found.skip(
            pattern,
            format!("{more} more matches over the {MAX_FILES}-file limit"),
        );
    }
    Ok(matches)
}

/// Paths the user wrote in a message that name files, e.g. `src/app.ts`,
/// `README.md`, `artifact:plan.md` or `src/**/*.test.ts`. Words that aren't
/// existing files (or globs with a folder) are ignored.
pub fn in_text(roots: &Roots, text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let word = word
            .trim_matches(|c: char| "`'\"()[]{}<>,;!?".contains(c))
            .trim_end_matches(['.', ':']);
        let looks_like_path = word.contains('/') || word.contains('.');
        if word.is_empty()
            || word.starts_with('@')
            || word.contains("://")
            || !looks_like_path
            || word.chars().all(|c| c.is_ascii_digit() || c == '.')
            || paths.iter().any(|p| p == word)
        {
            continue;
        }
        let named = if is_glob(word) {
            word.contains('/')
        } else {
            roots.resolve(word).is_ok_and(|p| p.is_file())
        };
        if named {
            paths.push(word.to_owned());
        }
        if paths.len() == MAX_TEXT_PATHS {
            break;
        }
    }
    paths
}

/// The glob "Always allow" offers for `paths`: the one file, or everything
/// under the deepest folder they share. Never `**`: allowing every file
/// takes its own dialog, so files without a shared folder get no suggestion.
pub fn suggest_glob(paths: &[&str]) -> Option<String> {
    let (first, rest) = paths.split_first()?;
    if rest.iter().all(|p| p == first) {
        return Some((*first).to_owned());
    }
    let mut common: Vec<&str> = first.split('/').collect();
    common.pop();
    for path in rest {
        let folders: Vec<&str> = path.split('/').collect();
        let folders = &folders[..folders.len() - 1];
        let shared = common
            .iter()
            .zip(folders)
            .take_while(|(a, b)| a == b)
            .count();
        common.truncate(shared);
    }
    (!common.is_empty()).then(|| format!("{}/**", common.join("/")))
}

/// Save what an agent sent under `artifact:external/<agent>/`. Also says,
/// per file, what wasn't saved.
pub fn save_received(
    artifacts: &Path,
    agent: &str,
    files: Vec<InFile>,
) -> (Vec<ReceivedFile>, Vec<String>) {
    let folder = attachments::sanitize(agent);
    let dir = artifacts.join(RECEIVED_FOLDER).join(&folder);
    let (mut saved, mut notes) = (Vec::new(), Vec::new());
    let mut total = 0;
    for file in files {
        let name = received_name(&file);
        total += file.bytes.len();
        if total > MAX_RECEIVED_BYTES {
            notes.push(format!(
                "{name} wasn't saved: over {} MB in all",
                MAX_RECEIVED_BYTES >> 20
            ));
            continue;
        }
        let result = std::fs::create_dir_all(&dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| attachments::save(&dir, &name, &file.bytes));
        match result {
            Ok(saved_name) => saved.push(ReceivedFile {
                path: format!("{ARTIFACT_PREFIX}{RECEIVED_FOLDER}/{folder}/{saved_name}"),
                bytes: file.bytes.len() as u64,
            }),
            Err(e) => notes.push(format!("{name} wasn't saved: {e:#}")),
        }
    }
    (saved, notes)
}

/// A plain file name, with an extension from the media type when it has none.
fn received_name(file: &InFile) -> String {
    let name = attachments::sanitize(file.name.as_deref().unwrap_or("file"));
    if name.contains('.') {
        return name;
    }
    let extension = match file.media_type.as_deref() {
        Some("text/markdown") => "md",
        Some("application/json") => "json",
        Some("application/pdf") => "pdf",
        Some("image/png") => "png",
        Some("image/jpeg") => "jpg",
        Some("image/gif") => "gif",
        Some("image/webp") => "webp",
        Some(t) if t.starts_with("text/") => "txt",
        _ => return name,
    };
    format!("{name}.{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worktree() -> (tempfile::TempDir, Roots) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (path, content) in [
            ("src/app.ts", "export const app = 1;\n"),
            ("src/store/tabs.ts", "export const tabs = [];\n"),
            ("src/store/tabs.test.ts", "test('tabs');\n"),
            ("README.md", "# Hi\n"),
            (".env", "API_KEY=abc\n"),
            (
                "config/keys.ts",
                "const key = 'sk-ant-abcdefghijklmnopqrstuv';\n",
            ),
            ("node_modules/x/index.js", "x\n"),
            (".gitignore", "node_modules\n"),
        ] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), content).unwrap();
        }
        std::fs::write(root.join("logo.bin"), [0u8, 159, 146, 150]).unwrap();
        std::fs::write(
            root.join("big.txt"),
            "x".repeat(MAX_FILE_BYTES as usize + 1),
        )
        .unwrap();
        let roots = Roots {
            cwd: root.to_path_buf(),
            artifacts: root.join(".artifacts"),
        };
        (dir, roots)
    }

    fn paths(found: &Found) -> Vec<&str> {
        found.files.iter().map(|f| f.path.as_str()).collect()
    }

    fn reason<'a>(found: &'a Found, path: &str) -> &'a str {
        let skipped = found.skipped.iter().find(|s| s.path == path);
        skipped.map(|s| s.reason.as_str()).unwrap_or("not skipped")
    }

    #[test]
    fn resolves_paths_and_globs_within_the_worktree() {
        let (_dir, roots) = worktree();
        let secrets = Secrets::new("");
        let patterns = [
            "src/**/*.ts",
            "./README.md",
            "../etc/passwd",
            "nope.ts",
            "src",
            "logo.bin",
            "big.txt",
            "**/index.js",
        ]
        .map(String::from);
        let found = find(&roots, &patterns, &secrets);
        assert_eq!(
            paths(&found),
            [
                "src/app.ts",
                "src/store/tabs.test.ts",
                "src/store/tabs.ts",
                "README.md"
            ]
        );
        assert_eq!(found.files[3].media_type, "text/markdown");
        assert_eq!(reason(&found, "../etc/passwd"), "outside the worktree");
        assert_eq!(reason(&found, "nope.ts"), NO_MATCH);
        assert!(reason(&found, "src").starts_with("a folder"));
        assert!(reason(&found, "logo.bin").starts_with("binary"));
        assert_eq!(reason(&found, "big.txt"), "over 2 MB");
        // Ignored folders aren't searched.
        assert_eq!(reason(&found, "**/index.js"), NO_MATCH);
    }

    #[test]
    fn flags_secret_files_and_contents() {
        let (_dir, roots) = worktree();
        let secrets = Secrets::new("*.secret\nconfig/prod/**");
        let found = find(&roots, &[".env".into(), "config/*.ts".into()], &secrets);
        assert!(found.files.iter().all(|f| f.secret), "{:?}", paths(&found));
        for path in [
            ".env.local",
            ".ENV",
            "config/.Env.Production",
            "ID_RSA",
            "deploy/KEY.PEM",
            "home/.SSH/config",
            "X.SECRET",
            "deploy/key.pem",
            "home/.ssh/config",
            "id_ed25519.pub",
            "a/.aws/credentials",
            "x.secret",
            "config/prod/db.yml",
        ] {
            assert!(secrets.matches(path), "{path}");
        }
        for path in [
            ".env.example",
            "src/environment.ts",
            "keys.md",
            "config/dev/db.yml",
        ] {
            assert!(!secrets.matches(path), "{path}");
        }
    }

    #[test]
    fn exact_paths_skip_ignored_files_and_git_in_any_case() {
        let (dir, roots) = worktree();
        let root = dir.path();
        std::fs::write(root.join(".gitignore"), "node_modules\n*.log\n").unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(root.join("logs/.gitignore"), "!keep.log\n").unwrap();
        for file in ["debug.log", "logs/keep.log", "logs/other.log"] {
            std::fs::write(root.join(file), "x\n").unwrap();
        }
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
        let patterns = [
            "node_modules/x/index.js",
            "debug.log",
            "logs/other.log",
            "logs/keep.log",
            ".GIT/config",
        ]
        .map(String::from);
        let found = find(&roots, &patterns, &Secrets::new(""));
        assert_eq!(paths(&found), ["logs/keep.log"]);
        assert_eq!(reason(&found, "node_modules/x/index.js"), IGNORED);
        assert_eq!(reason(&found, "debug.log"), IGNORED);
        assert_eq!(reason(&found, "logs/other.log"), IGNORED);
        assert_ne!(reason(&found, ".GIT/config"), "not skipped");
    }

    #[test]
    fn caps_the_number_and_size_of_files() {
        let (dir, roots) = worktree();
        for i in 0..MAX_FILES + 5 {
            std::fs::write(dir.path().join(format!("src/f{i:02}.txt")), "x").unwrap();
        }
        let found = find(&roots, &["src/*.txt".into()], &Secrets::new(""));
        assert_eq!(found.files.len(), MAX_FILES);
        assert_eq!(
            reason(&found, "src/*.txt"),
            "5 more matches over the 40-file limit"
        );

        let chunk = "y".repeat(MAX_FILE_BYTES as usize - 10);
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("chunk{i}.txt")), &chunk).unwrap();
        }
        let found = find(&roots, &["chunk*.txt".into()], &Secrets::new(""));
        assert_eq!(found.files.len(), 4);
        assert_eq!(
            reason(&found, "chunk4.txt"),
            "over the 8 MB limit for one message"
        );
    }

    #[test]
    fn finds_paths_written_in_a_message() {
        let (_dir, roots) = worktree();
        let text = "@River look at `src/app.ts`, README.md and src/**/*.test.ts. Not 1.5, e.g. or https://x.io/a.ts";
        assert_eq!(
            in_text(&roots, text),
            ["src/app.ts", "README.md", "src/**/*.test.ts"]
        );
    }

    #[test]
    fn suggests_the_shared_folder() {
        assert_eq!(suggest_glob(&["src/a.ts"]).as_deref(), Some("src/a.ts"));
        assert_eq!(
            suggest_glob(&["src/store/a.ts", "src/store/b/c.ts"]).as_deref(),
            Some("src/store/**")
        );
        // Files in different folders, or at the top, share none: no `**`.
        assert_eq!(suggest_glob(&["src/a.ts", "docs/b.md"]), None);
        assert_eq!(suggest_glob(&["a.ts", "b.ts"]), None);
        assert_eq!(suggest_glob(&[]), None);
    }

    #[test]
    fn saves_received_files_as_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: Option<&str>, media_type: &str, bytes: &[u8]| InFile {
            name: name.map(str::to_owned),
            media_type: Some(media_type.to_owned()),
            bytes: bytes.to_vec(),
        };
        let files = vec![
            file(Some("../../plan.md"), "text/markdown", b"# Plan"),
            file(Some("plan.md"), "text/markdown", b"# Plan 2"),
            file(None, "application/json", b"{}"),
        ];
        let (saved, notes) = save_received(dir.path(), "river", files);
        let saved: Vec<&str> = saved.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            saved,
            [
                "artifact:external/river/plan.md",
                "artifact:external/river/plan-2.md",
                "artifact:external/river/file.json"
            ]
        );
        assert!(notes.is_empty());
        let on_disk = std::fs::read(dir.path().join("external/river/plan-2.md")).unwrap();
        assert_eq!(on_disk, b"# Plan 2");
    }
}
