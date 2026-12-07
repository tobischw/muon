//! Finding an artifact the agent named without its folder.
//!
//! Attachments are saved as `artifact:attachments/<name>`, and agents told
//! that path often read `artifact:<name>` later. When a read names an
//! artifact that doesn't exist, the one artifact with that file name is
//! read instead; with none or several, the error lists the likeliest paths.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Roots;
use crate::protocol::ARTIFACT_PREFIX;

/// Most artifact entries looked at; a thread rarely has more than a few dozen.
const MAX_ENTRIES: usize = 5_000;
/// Most paths suggested in an error.
const MAX_SUGGESTIONS: usize = 5;
/// Where attachments are saved (`attachments::FOLDER`); suggested when
/// nothing shares the name, newest first.
const ATTACHMENTS: &str = "attachments";

/// What a missing artifact path turned out to mean.
pub(super) enum Found {
    /// The one artifact with that file name, resolved through `Roots`.
    Moved { path: PathBuf, shown: String },
    /// No single match: what to say instead.
    Missing(String),
}

/// Look for `raw` (an `artifact:` path that doesn't exist) elsewhere in the
/// artifacts folder.
pub(super) fn find(roots: &Roots, raw: &str) -> Found {
    let wanted = raw
        .strip_prefix(ARTIFACT_PREFIX)
        .map(Path::new)
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files = Vec::new();
    let mut budget = MAX_ENTRIES;
    collect(&roots.artifacts, &roots.artifacts, &mut files, &mut budget);
    let same_name: Vec<&Artifact> = files.iter().filter(|f| f.name() == wanted).collect();
    if let [only] = same_name.as_slice() {
        // Back through the same checks as any other path.
        let shown = format!("{ARTIFACT_PREFIX}{}", only.relative);
        if let Ok(path) = roots.resolve(&shown) {
            return Found::Moved { path, shown };
        }
    }
    let suggestions = suggestions(&files, &wanted);
    if suggestions.is_empty() {
        return Found::Missing(format!("No artifact at {raw}."));
    }
    Found::Missing(format!(
        "No artifact at {raw}. Did you mean {}?",
        or_list(&suggestions)
    ))
}

struct Artifact {
    /// Relative to the artifacts folder, with `/` separators.
    relative: String,
    modified: SystemTime,
}

impl Artifact {
    fn name(&self) -> &str {
        self.relative.rsplit('/').next().unwrap_or(&self.relative)
    }
}

/// Every regular file under `dir`, without following symlinks.
fn collect(root: &Path, dir: &Path, files: &mut Vec<Artifact>, budget: &mut usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(left) = budget.checked_sub(1) else {
            return;
        };
        *budget = left;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect(root, &path, files, budget);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(Artifact {
                relative: relative.to_string_lossy().replace('\\', "/"),
                modified: entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
}

/// Paths sharing the name, then sharing its stem (`shot-2.png` for
/// `shot.png`), then the newest attachments.
fn suggestions(files: &[Artifact], wanted: &str) -> Vec<String> {
    let stem = base_stem(wanted);
    let rank = |file: &Artifact| {
        if file.name() == wanted {
            Some(0)
        } else if !stem.is_empty() && base_stem(file.name()) == stem {
            Some(1)
        } else if file.relative.starts_with(&format!("{ATTACHMENTS}/")) {
            Some(2)
        } else {
            None
        }
    };
    let mut ranked: Vec<(u8, &Artifact)> = files
        .iter()
        .filter_map(|file| rank(file).map(|r| (r, file)))
        .collect();
    ranked.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb)
            .then(b.modified.cmp(&a.modified))
            .then(a.relative.cmp(&b.relative))
    });
    ranked
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, file)| format!("{ARTIFACT_PREFIX}{}", file.relative))
        .collect()
}

/// A file name without its extension and without the `-2` that saving a
/// second file of the same name adds.
fn base_stem(name: &str) -> &str {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    match stem.rsplit_once('-') {
        Some((base, n)) if !base.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => base,
        _ => stem,
    }
}

/// `a`, `a or b`, `a, b or c`.
fn or_list(items: &[String]) -> String {
    match items.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_drop_the_number_a_second_copy_gets() {
        assert_eq!(base_stem("attachment-2.png"), "attachment");
        assert_eq!(base_stem("attachment.png"), "attachment");
        assert_eq!(base_stem("my-notes.md"), "my-notes");
        assert_eq!(or_list(&["a".into(), "b".into(), "c".into()]), "a, b or c");
    }
}
