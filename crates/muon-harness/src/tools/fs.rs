//! Reading and editing files inside the working directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::OwnedMutexGuard;

use super::edits::{self, Replacement};
use super::focused::{self, LARGE_FILE_LINES, Mode, Reading, Request};
use super::reads::content_hash;
use super::{
    Access, CallView, ModelImage, Tool, ToolContext, ToolOutput, count, definition, parse_input,
};
use crate::assets;
use crate::protocol::Patch;

const DEFAULT_LINE_LIMIT: usize = 2000;
pub(super) const MAX_LINE_CHARS: usize = 2000;
/// The most text one read returns, about 25K tokens: past it, a partial
/// view with the offset to continue from.
pub(super) const MAX_READ_CHARS: usize = 100_000;
/// Patches shown in the UI are clipped to keep the event log small.
const MAX_PATCH_CHARS: usize = 100_000;

fn patch(path: String, before: &str, after: &str) -> Patch {
    let clip = |text: &str| text.chars().take(MAX_PATCH_CHARS).collect();
    Patch {
        path,
        before: clip(before),
        after: clip(after),
    }
}

/// An image file, for the model to look at and the UI to preview.
async fn read_image(path: &Path, media_type: &'static str, relative: String) -> ToolOutput {
    match assets::read_for_model(path).await {
        Some(base64) => ToolOutput::ok(format!("Image {relative}"), "image")
            .with_images(vec![relative])
            .with_image_for_model(ModelImage { media_type, base64 }),
        None => ToolOutput::error(format!(
            "{relative} is unreadable or larger than {:.1} MB. Save a smaller copy (e.g. \
             `sips -Z 1568 {relative} --out smaller.png`) and read that.",
            assets::MAX_MODEL_IMAGE_BYTES as f64 / 1e6
        )),
    }
}

/// Edits read, change and write a file. One lock per file keeps concurrent
/// edits (parallel calls in one reply, subagents sharing a worktree) from
/// losing each other's changes. Entries go away once no edit holds them.
static FILE_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

async fn lock_file(path: &Path) -> OwnedMutexGuard<()> {
    let lock = {
        let mut locks = FILE_LOCKS.lock().expect("file locks");
        locks.retain(|_, lock| lock.strong_count() > 0);
        match locks.get(path).and_then(Weak::upgrade) {
            Some(lock) => lock,
            None => {
                let lock = Arc::new(tokio::sync::Mutex::new(()));
                locks.insert(path.to_path_buf(), Arc::downgrade(&lock));
                lock
            }
        }
    };
    lock.lock_owned().await
}

/// Most bytes `read_file` and `edit_file` load: past this a file is a log,
/// data or a build output, better searched or read in parts.
const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

/// A file's bytes, or why not; `raw` is the path as the agent gave it.
async fn read_capped(path: &Path, raw: &str) -> Result<Vec<u8>, String> {
    let cannot = |e: std::io::Error| format!("Cannot read {raw}: {e}");
    let file = tokio::fs::File::open(path).await.map_err(cannot)?;
    let mut bytes = Vec::new();
    // One byte past the limit tells a file at the limit from a larger one.
    file.take(MAX_READ_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(cannot)?;
    if bytes.len() as u64 > MAX_READ_BYTES {
        return Err(format!(
            "{raw} is larger than {} MB, more than this tool reads. Search it with grep, or read \
             parts with bash (`head`, `tail`, `sed -n '100,200p'`).",
            MAX_READ_BYTES / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

/// Write a file by writing a temporary file beside it and renaming that into
/// place. Readers never see half a file, and the rename replaces the name
/// itself, so a symlink that appeared there after the path was resolved is
/// replaced, not followed. A file with other hard links is refused: one of
/// them may be outside the worktree, and the rename would quietly split
/// them. The file keeps its permissions.
async fn write_atomically(path: &Path, content: &str) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let existing = match tokio::fs::symlink_metadata(path).await {
        Ok(metadata) => Some(metadata),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if let Some(metadata) = &existing {
        if metadata.file_type().is_symlink() {
            return Err(std::io::Error::other("it became a symlink"));
        }
        if metadata.is_file() && metadata.nlink() > 1 {
            return Err(std::io::Error::other(
                "it's hard-linked to another file, which Muon doesn't write through",
            ));
        }
    }
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(std::io::Error::other("not a file path"));
    };
    let temp = dir.join(format!(
        ".{}.muon-{}.tmp",
        name.to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    let written = async {
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o666)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)
            .await?;
        file.write_all(content.as_bytes()).await?;
        file.flush().await?;
        if let Some(metadata) = &existing {
            let mode = metadata.permissions().mode() & 0o7777;
            file.set_permissions(std::fs::Permissions::from_mode(mode))
                .await?;
        }
        drop(file);
        tokio::fs::rename(&temp, path).await
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    written
}

fn path_view(verb: &str, input: &Value) -> CallView {
    CallView {
        title: format!("{verb} {}", input["path"].as_str().unwrap_or("file")),
        detail: None,
    }
}

/// "+3 −1" from a multiset comparison of lines. Cheap, and close enough for a UI hint.
fn line_delta(old: &str, new: &str) -> String {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for line in old.lines() {
        *counts.entry(line).or_default() -= 1;
    }
    for line in new.lines() {
        *counts.entry(line).or_default() += 1;
    }
    let added: i64 = counts.values().filter(|n| **n > 0).sum();
    let removed: i64 = -counts.values().filter(|n| **n < 0).sum::<i64>();
    match (added, removed) {
        (a, 0) => format!("+{a}"),
        (0, r) => format!("−{r}"),
        (a, r) => format!("+{a} −{r}"),
    }
}

pub struct ReadFile;

#[derive(Deserialize)]
struct ReadInput {
    path: String,
    offset: Option<usize>,
    limit: Option<usize>,
    // Efficient reads only (see `focused`).
    mode: Option<Mode>,
    symbol: Option<String>,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    force: bool,
}

impl ReadInput {
    /// `src/lib.rs#parse` names a symbol, unless a file is really called that.
    fn split_symbol(&mut self, ctx: &ToolContext) {
        if self.symbol.is_some() || ctx.resolve(&self.path).is_ok_and(|p| p.exists()) {
            return;
        }
        if let Some((path, symbol)) = self.path.rsplit_once('#')
            && !symbol.is_empty()
        {
            self.symbol = Some(symbol.to_owned());
            self.path = path.to_owned();
        }
    }
}

const READ_DESCRIPTION: &str = "Read a text file (numbered lines) or an image (png, jpg, gif, \
     webp), e.g. a screenshot you took. Use offset (1-based line) and limit for large files. One \
     read returns at most about 25K tokens; past that it says where to continue. Read a file \
     before editing it.";

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &'static str {
        "read_file"
    }
    fn description(&self) -> &'static str {
        READ_DESCRIPTION
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Path relative to the working directory"},
                "offset": {"type": "integer", "description": "First line to read, 1-based"},
                "limit": {"type": "integer", "description": "Maximum number of lines (default 2000)"}
            },
            "required": ["path"]
        })
    }
    fn efficient_definition(&self) -> Option<Value> {
        let description = format!(
            "Read a text file (numbered lines) or an image (png, jpg, gif, webp). Files over \
             {LARGE_FILE_LINES} lines open as their outline (definitions with line ranges) plus \
             their first lines; then read only what you need: `symbol` for one definition (e.g. \
             `parse_config`, `Config::load`, or `path#symbol`), `offset` and `limit` for a range, \
             `mode: \"outline\"` for structure alone, or `full: true` when you really need the \
             whole file. Re-reading a range you already have from an unchanged file returns \
             \"unchanged\" instead of the text; pass `force: true` to get it again. One read \
             returns at most about 25K tokens; past that it says where to continue."
        );
        Some(definition(
            self.name(),
            &description,
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path relative to the working directory"},
                    "offset": {"type": "integer", "description": "First line to read, 1-based"},
                    "limit": {"type": "integer", "description": "Maximum number of lines (default 2000)"},
                    "symbol": {"type": "string", "description": "A function, class, type, method or heading to read, with its doc comment"},
                    "mode": {"type": "string", "enum": ["outline"], "description": "outline: the file's definitions and line ranges, no bodies"},
                    "full": {"type": "boolean", "description": "Read the whole file, even a large one"},
                    "force": {"type": "boolean", "description": "Send the text even if you already read it"}
                },
                "required": ["path"]
            }),
        ))
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        let path = input["path"].as_str().unwrap_or("file");
        let title = match (input["symbol"].as_str(), input["mode"].as_str()) {
            (Some(symbol), _) => format!("Read {symbol} in {path}"),
            (None, Some("outline")) => format!("Outline {path}"),
            _ => format!("Read {path}"),
        };
        CallView {
            title,
            detail: None,
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let mut input: ReadInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        if ctx.reads.is_some() {
            input.split_symbol(ctx);
        }
        let (path, found_at) = match ctx.resolve_for_read(&input.path) {
            Ok(found) => found,
            Err(e) => return e,
        };
        let mut output = read_resolved(&input, &path, ctx).await;
        if let Some(found) = found_at
            && output.ok
        {
            // So the agent learns the real path.
            output.content = format!(
                "Read {found} (there's no {})\n{}",
                input.path, output.content
            );
        }
        output
    }
}

/// `read_file` once its path is resolved.
async fn read_resolved(input: &ReadInput, path: &Path, ctx: &ToolContext) -> ToolOutput {
    if path.is_dir() {
        return ToolOutput::error(format!(
            "{} is a directory. Use glob to list files.",
            input.path
        ));
    }
    if let Some(media_type) = assets::model_mime(path) {
        return read_image(path, media_type, ctx.display(path)).await;
    }
    let bytes = match read_capped(path, &input.path).await {
        Ok(b) => b,
        Err(e) => return ToolOutput::error(e),
    };
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return ToolOutput::error(format!("{} looks like a binary file.", input.path));
    }
    let text = String::from_utf8_lossy(&bytes);
    if let Some(ledger) = &ctx.reads {
        let shown = ctx.display(path);
        let reading = Reading {
            ledger,
            path,
            shown: &shown,
            text: &text,
        };
        let request = Request {
            offset: input.offset,
            limit: input.limit,
            mode: input.mode,
            symbol: input.symbol.as_deref(),
            full: input.full,
            force: input.force,
        };
        return focused::read(&reading, &request, DEFAULT_LINE_LIMIT);
    }
    let start = input.offset.unwrap_or(1).max(1);
    let limit = input.limit.unwrap_or(DEFAULT_LINE_LIMIT);
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let end = total.min((start - 1).saturating_add(limit));
    let page = focused::numbered(&lines, start, end);
    let mut out = format!("{}{}", page.text, focused::continuation(&page, end, total));
    if total == 0 {
        out.push_str("(empty file)");
    }
    let shown = page.end.saturating_sub(start - 1);
    ToolOutput::ok(out, count(shown, "line", "lines"))
}

pub struct WriteFile;

#[derive(Deserialize)]
struct WriteInput {
    path: String,
    content: String,
}

#[async_trait]
impl Tool for WriteFile {
    fn name(&self) -> &'static str {
        "write_file"
    }
    fn description(&self) -> &'static str {
        "Create a file, or replace a file's entire contents. Prefer edit_file for changes to existing files."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Path relative to the working directory"},
                "content": {"type": "string", "description": "The complete file contents"}
            },
            "required": ["path", "content"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Edit
    }
    fn view(&self, input: &Value) -> CallView {
        path_view("Write", input)
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: WriteInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let path = match ctx.resolve_for_write(&input.path) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let _lock = lock_file(&path).await;
        let old = read_capped(&path, &input.path)
            .await
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
        // Another agent (subagents share the worktree) or the user changed
        // it since this agent last saw it: replacing it whole would lose that.
        if let Some(ledger) = &ctx.reads
            && path.exists()
            && ledger.changed_since_seen(&path, content_hash(&old))
        {
            return ToolOutput::error(format!(
                "{} changed since you last read or wrote it (another agent or the user edited \
                 it). Read it again before replacing it, or change it with edit_file.",
                input.path
            ));
        }
        if let Some(parent) = path.parent()
            && let Err(e) = tokio::fs::create_dir_all(parent).await
        {
            return ToolOutput::error(format!("Cannot create {}: {e}", parent.display()));
        }
        match write_atomically(&path, &input.content).await {
            Ok(()) => {
                if let Some(ledger) = &ctx.reads {
                    let lines = input.content.lines().count();
                    ledger.record_write(&path, content_hash(&input.content), lines);
                }
                let relative = ctx.display(&path);
                let images = assets::preview_mime(&path)
                    .map(|_| vec![relative.clone()])
                    .unwrap_or_default();
                ToolOutput::ok(
                    format!("Wrote {relative}"),
                    line_delta(&old, &input.content),
                )
                .with_patch(patch(relative, &old, &input.content))
                .with_images(images)
            }
            Err(e) => ToolOutput::error(format!("Cannot write {}: {e}", input.path)),
        }
    }
}

pub struct EditFile;

#[derive(Deserialize)]
struct EditInput {
    path: String,
    old_string: Option<String>,
    new_string: Option<String>,
    #[serde(default)]
    replace_all: bool,
    /// Several replacements in one call, applied in order, all or nothing.
    edits: Option<Vec<Replacement>>,
}

impl EditInput {
    fn replacements(self) -> Result<(String, Vec<Replacement>), ToolOutput> {
        match (self.old_string, self.new_string, self.edits) {
            (Some(old_string), Some(new_string), None) => Ok((
                self.path,
                vec![Replacement {
                    old_string,
                    new_string,
                    replace_all: self.replace_all,
                }],
            )),
            (None, None, Some(edits)) if !edits.is_empty() => Ok((self.path, edits)),
            _ => Err(ToolOutput::error(
                "Pass either old_string and new_string, or a non-empty edits list.",
            )),
        }
    }
}

const EDIT_DESCRIPTION: &str = "Replace an exact string in a file. old_string must match the \
     file exactly (including whitespace) and be unique unless replace_all is true. Include enough \
     surrounding lines to make it unique. Never include the line-number prefixes read_file shows.";

#[async_trait]
impl Tool for EditFile {
    fn name(&self) -> &'static str {
        "edit_file"
    }
    fn description(&self) -> &'static str {
        EDIT_DESCRIPTION
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "old_string": {"type": "string", "description": "Exact text to replace"},
                "new_string": {"type": "string", "description": "Replacement text"},
                "replace_all": {"type": "boolean", "description": "Replace every occurrence"}
            },
            "required": ["path", "old_string", "new_string"]
        })
    }
    fn efficient_definition(&self) -> Option<Value> {
        let replacement = json!({
            "old_string": {"type": "string", "description": "Exact text to replace"},
            "new_string": {"type": "string", "description": "Replacement text"},
            "replace_all": {"type": "boolean", "description": "Replace every occurrence"}
        });
        let mut properties = json!({ "path": {"type": "string"} });
        for (key, value) in replacement.as_object().expect("an object") {
            properties[key] = value.clone();
        }
        properties["edits"] = json!({
            "type": "array",
            "description": "Several replacements in this file, applied in order, all or nothing (instead of old_string and new_string)",
            "items": {
                "type": "object",
                "properties": replacement,
                "required": ["old_string", "new_string"]
            }
        });
        Some(definition(
            self.name(),
            "Replace exact text in a file. Read the region you'll change first, not the whole \
             file. old_string must match exactly, including whitespace. When it occurs more than \
             once, the occurrence inside lines you've read is used; otherwise add surrounding \
             lines to make it unique, or set replace_all. Never include the line-number prefixes \
             read_file shows. For several changes to one file, pass `edits` in one call.",
            json!({ "type": "object", "properties": properties, "required": ["path"] }),
        ))
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Edit
    }
    fn view(&self, input: &Value) -> CallView {
        path_view("Edit", input)
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: EditInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let (raw_path, replacements) = match input.replacements() {
            Ok(r) => r,
            Err(e) => return e,
        };
        let path = match ctx.resolve_for_write(&raw_path) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let _lock = lock_file(&path).await;
        let text = match read_capped(&path, &raw_path).await.and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| format!("{raw_path} isn't UTF-8 text."))
        }) {
            Ok(t) => t,
            Err(e) => return ToolOutput::error(e),
        };
        let hash = content_hash(&text);
        let known = ctx
            .reads
            .as_ref()
            .map(|ledger| ledger.known(&path, hash))
            .unwrap_or_default();
        let changed = ctx
            .reads
            .as_ref()
            .is_some_and(|ledger| ledger.changed_since_seen(&path, hash));
        let applied = match edits::apply(&text, &replacements, known, &raw_path) {
            Ok(applied) => applied,
            Err(message) => return ToolOutput::error(message),
        };
        match write_atomically(&path, &applied.text).await {
            Ok(()) => {
                if let Some(ledger) = &ctx.reads {
                    ledger.record_edit(&path, hash, content_hash(&applied.text), &applied.hunks);
                }
                let relative = ctx.display(&path);
                let (before, after) = shown_change(&replacements);
                let mut message = format!("Edited {relative}");
                for note in &applied.notes {
                    message.push_str(&format!("\n{note}"));
                }
                if changed {
                    message.push_str(
                        "\nThe file changed since you last read it (another agent or the user \
                         edited it), so it carries changes you haven't seen. Read it again if \
                         they matter.",
                    );
                }
                ToolOutput::ok(message, line_delta(&text, &applied.text))
                    .with_patch(patch(relative, &before, &after))
            }
            Err(e) => ToolOutput::error(format!("Cannot write {raw_path}: {e}")),
        }
    }
}

/// What the transcript shows of an edit: the replaced and new text, with
/// several replacements' hunks one after another.
fn shown_change(replacements: &[Replacement]) -> (String, String) {
    const BETWEEN_HUNKS: &str = "\n⋯\n";
    let join = |part: fn(&Replacement) -> &str| {
        replacements
            .iter()
            .map(part)
            .collect::<Vec<_>>()
            .join(BETWEEN_HUNKS)
    };
    (join(|r| &r.old_string), join(|r| &r.new_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(dir: &std::path::Path) -> ToolContext {
        ToolContext::in_dir(dir)
    }

    #[tokio::test]
    async fn write_then_edit_then_read() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx(dir.path());
        let out = WriteFile
            .run(json!({"path": "a/b.txt", "content": "one\ntwo\n"}), &ctx)
            .await;
        assert!(out.ok);
        assert_eq!(out.summary, "+2");

        let out = EditFile
            .run(
                json!({"path": "a/b.txt", "old_string": "two", "new_string": "three"}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(out.summary, "+1 −1");
        let patch = out.patch.unwrap();
        assert_eq!(
            (
                patch.path.as_str(),
                patch.before.as_str(),
                patch.after.as_str()
            ),
            ("a/b.txt", "two", "three")
        );

        let out = ReadFile.run(json!({"path": "a/b.txt"}), &ctx).await;
        assert!(out.content.contains("     2\tthree"));
        assert_eq!(out.summary, "2 lines");
    }

    #[tokio::test]
    async fn reading_an_image_shows_it_to_the_model() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("shot.png"), b"\x89PNG\r\n\x1a\n\0").unwrap();
        let out = ReadFile
            .run(json!({"path": "shot.png"}), &ctx(dir.path()))
            .await;
        assert!(out.ok);
        assert_eq!(out.images, vec!["shot.png"]);
        assert_eq!(out.image_for_model.unwrap().media_type, "image/png");
    }

    #[tokio::test]
    async fn writes_never_follow_a_dangling_symlink_out_of_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("planted.txt");
        std::os::unix::fs::symlink(&target, dir.path().join("link.txt")).unwrap();
        let out = WriteFile
            .run(
                json!({"path": "link.txt", "content": "x"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.ok);
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn writes_replace_the_file_and_keep_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("run.sh");
        std::fs::write(&script, "echo old\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ctx = ctx(dir.path());
        let out = WriteFile
            .run(json!({"path": "run.sh", "content": "echo new\n"}), &ctx)
            .await;
        assert!(out.ok, "{}", out.content);
        let out = EditFile
            .run(
                json!({"path": "run.sh", "old_string": "new", "new_string": "newer"}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(std::fs::read_to_string(&script).unwrap(), "echo newer\n");
        let mode = std::fs::metadata(&script).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        // No temporary files left behind.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn writes_refuse_hard_linked_files() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("target.txt");
        std::fs::write(&target, "original").unwrap();
        std::fs::hard_link(&target, dir.path().join("link.txt")).unwrap();
        let ctx = ctx(dir.path());
        let out = WriteFile
            .run(json!({"path": "link.txt", "content": "x"}), &ctx)
            .await;
        assert!(!out.ok);
        assert!(out.content.contains("hard-linked"), "{}", out.content);
        let out = EditFile
            .run(
                json!({"path": "link.txt", "old_string": "original", "new_string": "x"}),
                &ctx,
            )
            .await;
        assert!(!out.ok);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original");
    }

    #[tokio::test]
    async fn reads_stop_at_a_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let big = std::fs::File::create(dir.path().join("big.log")).unwrap();
        big.set_len(MAX_READ_BYTES + 1).unwrap();
        let out = ReadFile
            .run(json!({"path": "big.log"}), &ctx(dir.path()))
            .await;
        assert!(!out.ok);
        assert!(out.content.contains("larger than 16 MB"), "{}", out.content);
    }

    #[tokio::test]
    async fn long_reads_stop_at_about_25k_tokens_with_the_offset_to_go_on() {
        let dir = tempfile::tempdir().unwrap();
        // 1,000 lines of 1,000 characters: about a megabyte, in range of the line limit.
        let line = "x".repeat(1000);
        let text: String = (0..1000).map(|_| format!("{line}\n")).collect();
        std::fs::write(dir.path().join("wide.txt"), &text).unwrap();
        for ctx in [ctx(dir.path()), efficient(dir.path())] {
            let out = ReadFile
                .run(json!({"path": "wide.txt", "full": true}), &ctx)
                .await;
            assert!(out.ok);
            assert!(
                out.content.len() <= MAX_READ_CHARS + 200,
                "{}",
                out.content.len()
            );
            // 1,008 characters a numbered line: 99 of them fit.
            assert!(out.content.contains("    99\t"));
            assert!(!out.content.contains("   100\t"));
            assert!(
                out.content.contains("stops at line 99 of 1000")
                    && out.content.contains("Continue with offset 100."),
                "{}",
                &out.content[out.content.len() - 200..]
            );
            let next = ReadFile
                .run(
                    json!({"path": "wide.txt", "offset": 100, "limit": 10}),
                    &ctx,
                )
                .await;
            assert!(next.content.contains("   100\t") && next.content.contains("   109\t"));
            assert!(
                next.content
                    .ends_with("… 891 more lines. Use offset to continue.\n")
            );
        }
    }

    #[tokio::test]
    async fn file_tools_refuse_secrets_inside_a_project_at_home() {
        let Some(home) = dirs::home_dir() else {
            return;
        };
        // A project opened at `~` (not a git repository, so no worktree).
        let ctx = ctx(&home);
        for path in [".muon/config.json", ".ssh/id_ed25519", ".zshenv"] {
            let read = ReadFile.run(json!({ "path": path }), &ctx).await;
            assert!(!read.ok, "{path}");
            assert!(read.content.contains("credentials"), "{}", read.content);
        }
        // Writes go through the same check (`confine`); not tried here, as
        // a regression would overwrite the real file.
    }

    /// A context whose artifacts hold `files` (paths inside the artifacts folder).
    fn with_artifacts(dir: &std::path::Path, files: &[&str]) -> ToolContext {
        let ctx = ctx(dir);
        for file in files {
            let path = ctx.roots.artifacts.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("contents of {file}")).unwrap();
        }
        ctx
    }

    #[tokio::test]
    async fn an_artifact_named_without_its_folder_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = with_artifacts(
            dir.path(),
            &["attachments/notes.md", "screenshots/home.png"],
        );
        let out = ReadFile
            .run(json!({"path": "artifact:notes.md"}), &ctx)
            .await;
        assert!(out.ok, "{}", out.content);
        assert!(
            out.content
                .starts_with("Read artifact:attachments/notes.md (there's no artifact:notes.md)"),
            "{}",
            out.content
        );
        assert!(out.content.contains("contents of attachments/notes.md"));
    }

    #[tokio::test]
    async fn several_or_no_matches_suggest_paths() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = with_artifacts(
            dir.path(),
            &[
                "attachments/attachment.png",
                "attachments/attachment-2.png",
                "attachments/other.txt",
                "drafts/attachment.png",
                "screenshots/home.png",
            ],
        );
        let read = |path: &'static str| ReadFile.run(json!({ "path": path }), &ctx);
        let ambiguous = read("artifact:attachment.png").await;
        assert!(!ambiguous.ok);
        assert!(
            ambiguous
                .content
                .starts_with("No artifact at artifact:attachment.png. Did you mean "),
            "{}",
            ambiguous.content
        );
        for path in [
            "artifact:attachments/attachment.png",
            "artifact:drafts/attachment.png",
            "artifact:attachments/attachment-2.png",
        ] {
            assert!(ambiguous.content.contains(path), "{}", ambiguous.content);
        }
        assert!(!ambiguous.content.contains("home.png"));

        // Nothing shares the name: the newest attachments.
        let missing = read("artifact:report.pdf").await;
        assert!(!missing.ok);
        assert!(missing.content.contains("artifact:attachments/other.txt"));
        assert!(!missing.content.contains("screenshots"));

        let empty = tempfile::tempdir().unwrap();
        let out = ReadFile
            .run(
                json!({"path": "artifact:x.png"}),
                &ToolContext::in_dir(empty.path()),
            )
            .await;
        assert_eq!(out.content, "No artifact at artifact:x.png.");
    }

    #[tokio::test]
    async fn writes_to_a_missing_artifact_are_never_redirected() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = with_artifacts(dir.path(), &["attachments/notes.md"]);
        let out = WriteFile
            .run(json!({"path": "artifact:notes.md", "content": "new"}), &ctx)
            .await;
        assert!(out.ok, "{}", out.content);
        let artifacts = &ctx.roots.artifacts;
        assert_eq!(
            std::fs::read_to_string(artifacts.join("notes.md")).unwrap(),
            "new"
        );
        assert_eq!(
            std::fs::read_to_string(artifacts.join("attachments/notes.md")).unwrap(),
            "contents of attachments/notes.md"
        );
        let edit = EditFile
            .run(
                json!({"path": "artifact:drafts/notes.md", "old_string": "contents", "new_string": "x"}),
                &ctx,
            )
            .await;
        assert!(!edit.ok);
    }

    #[tokio::test]
    async fn edits_and_writes_refuse_git_internals() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join(".git/config"), "[core]\n").unwrap();
        let ctx = ctx(dir.path());
        for path in [
            ".git/config",
            ".GIT/config",
            ".git",
            "sub/.Git/hooks/pre-commit",
        ] {
            let out = WriteFile
                .run(json!({"path": path, "content": "x"}), &ctx)
                .await;
            assert!(!out.ok, "{path}");
            assert!(out.content.contains(".git"), "{}", out.content);
        }
        let out = EditFile
            .run(
                json!({"path": ".git/config", "old_string": "[core]", "new_string": "[core]\nfsmonitor = x"}),
                &ctx,
            )
            .await;
        assert!(!out.ok);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".git/config")).unwrap(),
            "[core]\n"
        );
        // Reading stays allowed, and look-alike names are ordinary files.
        assert!(ReadFile.run(json!({"path": ".git/config"}), &ctx).await.ok);
        assert!(
            WriteFile
                .run(json!({"path": ".gitignore", "content": "x"}), &ctx)
                .await
                .ok
        );
    }

    #[tokio::test]
    async fn concurrent_edits_to_one_file_keep_every_change() {
        let dir = tempfile::tempdir().unwrap();
        let original: String = (0..30).map(|i| format!("<{i}>\n")).collect();
        std::fs::write(dir.path().join("f.txt"), original).unwrap();
        let ctx = ctx(dir.path());
        let edits = (0..30).map(|i| {
            EditFile.run(
                json!({"path": "f.txt", "old_string": format!("<{i}>"), "new_string": format!("[{i}]")}),
                &ctx,
            )
        });
        for out in futures::future::join_all(edits).await {
            assert!(out.ok, "{}", out.content);
        }
        let text = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert!(!text.contains('<'), "lost updates:\n{text}");
    }

    #[tokio::test]
    async fn images_too_large_for_the_model_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        // A PNG by its signature that can't be decoded, so fitting can't shrink it.
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(4 * 1024 * 1024, 0);
        std::fs::write(dir.path().join("big.png"), big).unwrap();
        let out = ReadFile
            .run(json!({"path": "big.png"}), &ctx(dir.path()))
            .await;
        assert!(!out.ok);
        assert!(out.image_for_model.is_none());
    }

    /// A context with efficient reads on.
    fn efficient(dir: &std::path::Path) -> ToolContext {
        let mut ctx = ToolContext::in_dir(dir);
        ctx.reads = Some(Arc::default());
        ctx
    }

    #[tokio::test]
    async fn files_changed_since_the_agent_saw_them_are_noted_or_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        let ctx = efficient(dir.path());
        ReadFile.run(json!({"path": "f.txt"}), &ctx).await;

        // Unchanged since the read: no note.
        let edit =
            |old: &str, new: &str| json!({"path": "f.txt", "old_string": old, "new_string": new});
        let out = EditFile.run(edit("one", "1"), &ctx).await;
        assert_eq!(out.content, "Edited f.txt");

        // Someone else changes it: the edit applies, and says so.
        std::fs::write(&file, "1\ntwo\nthree\n").unwrap();
        let out = EditFile.run(edit("two", "2"), &ctx).await;
        assert!(out.ok, "{}", out.content);
        assert!(
            out.content.contains("changed since you last read it"),
            "{}",
            out.content
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\n2\nthree\n");

        // A whole-file write over someone else's change is refused…
        std::fs::write(&file, "theirs\n").unwrap();
        let write = json!({"path": "f.txt", "content": "mine\n"});
        let out = WriteFile.run(write.clone(), &ctx).await;
        assert!(!out.ok);
        assert!(
            out.content
                .contains("changed since you last read or wrote it")
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs\n");
        // …until the agent reads it again.
        ReadFile.run(json!({"path": "f.txt"}), &ctx).await;
        assert!(WriteFile.run(write.clone(), &ctx).await.ok);
        // Its own writes don't count, and files it never saw are written as before.
        assert!(WriteFile.run(write, &ctx).await.ok);
        let new = json!({"path": "g.txt", "content": "x\n"});
        std::fs::write(dir.path().join("g.txt"), "unseen\n").unwrap();
        assert!(WriteFile.run(new, &ctx).await.ok);
    }

    #[tokio::test]
    async fn edits_use_the_occurrence_the_agent_read() {
        let dir = tempfile::tempdir().unwrap();
        let text: String = (1..=600)
            .map(|n| {
                if [10, 300, 500].contains(&n) {
                    "x = 1\n".to_owned()
                } else {
                    format!("line {n}\n")
                }
            })
            .collect();
        std::fs::write(dir.path().join("f.txt"), text).unwrap();
        let ctx = efficient(dir.path());
        let edit = json!({"path": "f.txt", "old_string": "x = 1", "new_string": "x = 2"});

        let read = ReadFile
            .run(json!({"path": "f.txt", "offset": 490, "limit": 20}), &ctx)
            .await;
        assert_eq!(read.summary, "lines 490–509");
        let out = EditFile.run(edit.clone(), &ctx).await;
        assert!(out.ok, "{}", out.content);
        let lines: Vec<String> = std::fs::read_to_string(dir.path().join("f.txt"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            (&*lines[9], &*lines[299], &*lines[499]),
            ("x = 1", "x = 1", "x = 2")
        );

        // Neither remaining match was read.
        let out = EditFile.run(edit, &ctx).await;
        assert!(!out.ok);
        assert!(
            out.content
                .contains("matches 2 times in f.txt (lines 10, 300)"),
            "{}",
            out.content
        );
    }

    #[tokio::test]
    async fn several_edits_apply_together_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "one\ntwo\nthree\n").unwrap();
        let ctx = efficient(dir.path());
        let failing = json!({"path": "f.txt", "edits": [
            {"old_string": "one", "new_string": "1"},
            {"old_string": "four", "new_string": "4"}
        ]});
        let out = EditFile.run(failing, &ctx).await;
        assert!(!out.ok);
        assert!(
            out.content
                .starts_with("Edit 2 of 2: old_string was not found")
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("f.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );

        let both = json!({"path": "f.txt", "edits": [
            {"old_string": "one", "new_string": "1"},
            {"old_string": "three", "new_string": "3"}
        ]});
        let out = EditFile.run(both, &ctx).await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("f.txt")).unwrap(),
            "1\ntwo\n3\n"
        );
        let patch = out.patch.unwrap();
        assert_eq!(
            (patch.before.as_str(), patch.after.as_str()),
            ("one\n⋯\nthree", "1\n⋯\n3")
        );

        let neither = json!({"path": "f.txt"});
        assert!(!EditFile.run(neither, &ctx).await.ok);
    }

    #[tokio::test]
    async fn a_path_can_name_a_symbol() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("lib.rs"),
            "fn alpha() {\n    1\n}\n\nfn beta() {}\n",
        )
        .unwrap();
        let ctx = efficient(dir.path());
        let out = ReadFile.run(json!({"path": "lib.rs#alpha"}), &ctx).await;
        assert!(
            out.content
                .starts_with("fn alpha (1-3) in lib.rs, lines 1-5:"),
            "{}",
            out.content
        );
        // Without efficient reads, `#` is part of the name.
        let plain = ReadFile
            .run(
                json!({"path": "lib.rs#alpha"}),
                &ToolContext::in_dir(dir.path()),
            )
            .await;
        assert!(!plain.ok);
    }

    #[tokio::test]
    async fn edit_rejects_ambiguous_match() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "x\nx\n").unwrap();
        let out = EditFile
            .run(
                json!({"path": "f.txt", "old_string": "x", "new_string": "y"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.ok);
        assert!(out.content.contains("matches 2 times"));
    }
}
