//! Project memory files: facts and preferences people or agents chose to
//! keep, one `- ` bullet per entry under a short heading. The shared file is
//! `MEMORY.md` in the project's checkout; the private one lives under
//! `~/.muon`. People edit them by hand too, so parsing is tolerant: other
//! text, blank lines and other bullet styles survive a round trip, and only
//! the entries that change move.

/// The shared memory file, at the root of the project's checkout.
pub const SHARED_FILE: &str = "MEMORY.md";

/// Most characters in one entry: memory is short facts, not documents.
pub const MAX_ENTRY_CHARS: usize = 300;

/// What a new file starts with.
const HEADING: &str = "# Memory";

/// A memory file as written: its lines, with the entries found among them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryFile {
    lines: Vec<String>,
}

/// One entry: the lines it spans (a bullet and its indented continuation)
/// and its text on one line.
struct Entry {
    start: usize,
    end: usize,
    text: String,
}

impl MemoryFile {
    pub fn parse(text: &str) -> Self {
        Self {
            lines: text.lines().map(str::to_owned).collect(),
        }
    }

    pub fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }

    /// Every entry's text, in file order.
    pub fn entries(&self) -> Vec<String> {
        self.spans().into_iter().map(|e| e.text).collect()
    }

    /// Whether an entry says the same as `text`, ignoring case and spacing.
    pub fn contains(&self, text: &str) -> bool {
        self.find(text).is_some()
    }

    /// Add `text` after the last entry, or under the heading when there are
    /// none (starting the file if it's empty).
    pub fn add(&mut self, text: &str) {
        let line = format!("- {text}");
        if let Some(last) = self.spans().last() {
            self.lines.insert(last.end, line);
            return;
        }
        while self.lines.last().is_some_and(|l| l.trim().is_empty()) {
            self.lines.pop();
        }
        if self.lines.is_empty() {
            self.lines.push(HEADING.to_owned());
        }
        self.lines.push(String::new());
        self.lines.push(line);
    }

    /// Put `new` where the entry saying `old` is, returning that entry as
    /// it was written; `None` when there's none.
    pub fn replace(&mut self, old: &str, new: &str) -> Option<String> {
        let entry = self.find(old)?;
        let marker = bullet(&self.lines[entry.start]).map_or('-', |(marker, _)| marker);
        let line = format!("{marker} {new}");
        self.lines.splice(entry.start..entry.end, [line]);
        Some(entry.text)
    }

    /// Remove the entry saying `text`, returning it as it was written;
    /// `None` when there's none.
    pub fn remove(&mut self, text: &str) -> Option<String> {
        let entry = self.find(text)?;
        self.lines.drain(entry.start..entry.end);
        Some(entry.text)
    }

    fn find(&self, text: &str) -> Option<Entry> {
        let wanted = normalized(text);
        self.spans()
            .into_iter()
            .find(|e| normalized(&e.text) == wanted)
    }

    /// The entries: top-level bullets outside code fences, each with the
    /// indented lines right under it.
    fn spans(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Vec::new();
        let mut fenced = false;
        let mut open = false;
        for (i, line) in self.lines.iter().enumerate() {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                open = false;
                continue;
            }
            if fenced {
                continue;
            }
            if let Some((_, text)) = bullet(line) {
                entries.push(Entry {
                    start: i,
                    end: i + 1,
                    text: text.trim().to_owned(),
                });
                open = true;
            } else if open && line.starts_with([' ', '\t']) && !line.trim().is_empty() {
                let entry = entries.last_mut().expect("an open entry");
                entry.end = i + 1;
                entry.text.push(' ');
                entry.text.push_str(line.trim());
            } else {
                open = false;
            }
        }
        entries.retain(|e| !e.text.is_empty());
        entries
    }
}

/// A top-level bullet's marker and text: `- `, `* ` or `+ `, unindented.
fn bullet(line: &str) -> Option<(char, &str)> {
    let marker = line
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '*' | '+'))?;
    line[1..].strip_prefix(' ').map(|text| (marker, text))
}

/// Whether two entries say the same, ignoring case and spacing.
pub fn same_entry(a: &str, b: &str) -> bool {
    normalized(a) == normalized(b)
}

/// How entries are compared: case and spacing don't make a new one.
fn normalized(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// `text` as one entry: on one line, trimmed, short, and not a secret. The
/// error says what to change.
pub fn clean_entry(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.strip_prefix("- ").map(str::to_owned).unwrap_or(text);
    if text.is_empty() {
        return Err("The entry is empty.".into());
    }
    if text.chars().count() > MAX_ENTRY_CHARS {
        return Err(format!(
            "Keep an entry under {MAX_ENTRY_CHARS} characters: one short fact or preference."
        ));
    }
    if looks_like_secret(&text) {
        return Err("That looks like a key or token. Never keep secrets in memory.".into());
    }
    Ok(text)
}

/// A long run of letters and digits, mixed, like an API key or token.
fn looks_like_secret(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .any(|word| {
            word.len() >= 32
                && word.chars().any(|c| c.is_ascii_digit())
                && word.chars().any(|c| c.is_ascii_alphabetic())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAND_WRITTEN: &str = "\
# Team notes

Things we agreed on.

- We deploy with fly
* Tests run with `pnpm test`,
  never with npm
- Keep PRs small

```sh
- not an entry
```

Footer text.
";

    #[test]
    fn hand_edits_survive_a_round_trip() {
        let file = MemoryFile::parse(HAND_WRITTEN);
        assert_eq!(file.render(), HAND_WRITTEN);
        assert_eq!(
            file.entries(),
            [
                "We deploy with fly",
                "Tests run with `pnpm test`, never with npm",
                "Keep PRs small",
            ]
        );
    }

    #[test]
    fn only_the_changed_entry_moves() {
        let mut file = MemoryFile::parse(HAND_WRITTEN);
        assert_eq!(
            file.replace(
                "tests run with `pnpm test`,   never with npm",
                "Tests run with `pnpm vitest`"
            )
            .as_deref(),
            Some("Tests run with `pnpm test`, never with npm")
        );
        assert_eq!(
            file.remove("we deploy with FLY").as_deref(),
            Some("We deploy with fly")
        );
        file.add("Main is protected");
        let expected = HAND_WRITTEN
            .replace("- We deploy with fly\n", "")
            .replace(
                "* Tests run with `pnpm test`,\n  never with npm",
                "* Tests run with `pnpm vitest`",
            )
            .replace(
                "- Keep PRs small\n",
                "- Keep PRs small\n- Main is protected\n",
            );
        assert_eq!(file.render(), expected);
        assert!(file.remove("We deploy with fly").is_none(), "already gone");
        assert!(file.replace("Nothing like this", "x").is_none());
    }

    #[test]
    fn a_new_file_gets_a_heading() {
        let mut file = MemoryFile::parse("");
        assert!(file.entries().is_empty());
        file.add("We deploy with fly");
        file.add("Use tabs");
        assert_eq!(
            file.render(),
            "# Memory\n\n- We deploy with fly\n- Use tabs\n"
        );
        let mut notes = MemoryFile::parse("# Mine\n\nJust prose.\n\n");
        notes.add("Use tabs");
        assert_eq!(notes.render(), "# Mine\n\nJust prose.\n\n- Use tabs\n");
    }

    #[test]
    fn duplicates_are_found_regardless_of_case_and_spacing() {
        let file = MemoryFile::parse("- We deploy with  Fly\n");
        assert!(file.contains("we deploy with fly"));
        assert!(!file.contains("We deploy with fly.io"));
    }

    #[test]
    fn entries_are_one_short_line_and_never_secrets() {
        assert_eq!(
            clean_entry("  - Deploy\n with fly ").unwrap(),
            "Deploy with fly"
        );
        assert!(clean_entry("   ").is_err());
        assert!(clean_entry(&"x".repeat(MAX_ENTRY_CHARS + 1)).is_err());
        assert!(clean_entry("The key is sk-ant-api03-abcdefghijklmnop1234567890ABCD").is_err());
        assert!(clean_entry("Use the `useWorkspaceSelectionStore` hook").is_ok());
    }
}
