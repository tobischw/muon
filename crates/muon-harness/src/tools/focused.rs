//! `read_file` with efficient reads on (`agent.efficientReads`): structure
//! first, then just the parts the agent asks for, and nothing it already
//! has. Large files open as their outline plus their first lines; a
//! symbol reads one definition; a range the model was already sent from
//! an unchanged file comes back as a one-line "unchanged".

use std::path::Path;

use serde::Deserialize;

use super::fs::{MAX_LINE_CHARS, MAX_READ_CHARS};
use super::outline::{self, Symbol};
use super::reads::{EarlierRead, ReadLedger, content_hash};
use super::{ToolOutput, count};

/// Files longer than this open as outline and head unless a range is asked for.
pub const LARGE_FILE_LINES: usize = 400;
/// How many lines a large file opens with.
pub const HEAD_LINES: usize = 80;
/// Lines shown around a symbol, past its doc comments and attributes.
const CONTEXT_LINES: usize = 2;
/// How many top-level names a failed symbol lookup suggests.
const MAX_SUGGESTED: usize = 30;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Outline,
}

/// What to read, beyond the path.
pub struct Request<'a> {
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub mode: Option<Mode>,
    pub symbol: Option<&'a str>,
    pub full: bool,
    /// Send it even if the model already has it.
    pub force: bool,
}

/// One file version being read, and who's reading it.
pub struct Reading<'a> {
    pub ledger: &'a ReadLedger,
    pub path: &'a Path,
    /// How the path is shown to the model.
    pub shown: &'a str,
    pub text: &'a str,
}

impl Reading<'_> {
    fn lines(&self) -> Vec<&str> {
        self.text.lines().collect()
    }

    fn hash(&self) -> u64 {
        content_hash(self.text)
    }
}

pub fn read(reading: &Reading, request: &Request, default_limit: usize) -> ToolOutput {
    let total = reading.text.lines().count();
    if request.mode == Some(Mode::Outline) {
        return outline_only(reading, request.force, total);
    }
    if let Some(symbol) = request.symbol {
        return symbol_read(reading, symbol, request.force);
    }
    let ranged = request.offset.is_some() || request.limit.is_some();
    if ranged || request.full || total <= LARGE_FILE_LINES {
        let start = request.offset.unwrap_or(1).max(1);
        let limit = request.limit.unwrap_or(default_limit);
        return range(reading, start, limit, request.force);
    }
    opening(reading, request.force, total)
}

/// Lines numbered for the model, and the last one they reach.
pub(super) struct Page {
    pub text: String,
    /// The last line shown (1-based); `start - 1` when none was.
    pub end: usize,
}

/// `lines[start..=end]` (1-based) numbered like `cat -n`, long lines
/// clipped, stopping early once the text reaches [`MAX_READ_CHARS`]. At
/// least one line is always shown, so a read always moves on.
pub(super) fn numbered(lines: &[&str], start: usize, end: usize) -> Page {
    let mut page = Page {
        text: String::new(),
        end: start.saturating_sub(1),
    };
    for (i, line) in lines.iter().enumerate().take(end).skip(start - 1) {
        let line: String = line.chars().take(MAX_LINE_CHARS).collect();
        let numbered = format!("{:>6}\t{line}\n", i + 1);
        if page.end >= start && page.text.len() + numbered.len() > MAX_READ_CHARS {
            break;
        }
        page.text.push_str(&numbered);
        page.end = i + 1;
    }
    page
}

/// What follows a page that was asked to reach `end` of `total` lines: a
/// partial-view notice when the size cap stopped it early, else how many
/// lines are left.
pub(super) fn continuation(page: &Page, end: usize, total: usize) -> String {
    if page.end < end {
        return format!(
            "… Partial view: this read stops at line {} of {total} to stay within about 25K \
             tokens. Continue with offset {}.\n",
            page.end,
            page.end + 1
        );
    }
    if end < total {
        return format!("… {} more lines. Use offset to continue.\n", total - end);
    }
    String::new()
}

/// The note for a read the model already has.
fn unchanged(what: &str, shown: &str, earlier: EarlierRead) -> ToolOutput {
    let when = match earlier.ago {
        0 => "earlier in this step".to_owned(),
        1 => format!("at step {} (1 step ago)", earlier.step),
        ago => format!("at step {} ({ago} steps ago)", earlier.step),
    };
    ToolOutput::ok(
        format!(
            "Unchanged since you read {what} of {shown} {when}; it's still in your context. \
             Pass `force: true` to get it again."
        ),
        "unchanged",
    )
}

fn range(reading: &Reading, start: usize, limit: usize, force: bool) -> ToolOutput {
    let lines = reading.lines();
    let total = lines.len();
    if total == 0 {
        return ToolOutput::ok("(empty file)", "empty");
    }
    if start > total {
        return ToolOutput::ok(
            format!(
                "{} has {total} lines; offset {start} is past the end.",
                reading.shown
            ),
            "past the end",
        );
    }
    let end = total.min((start - 1).saturating_add(limit));
    let hash = reading.hash();
    if !force && let Some(earlier) = reading.ledger.already_sent(reading.path, hash, start, end) {
        return unchanged(&format!("lines {start}-{end}"), reading.shown, earlier);
    }
    let page = numbered(&lines, start, end);
    let out = format!("{}{}", page.text, continuation(&page, end, total));
    let end = page.end;
    reading.ledger.record_read(reading.path, hash, start, end);
    let summary = if start == 1 && end == total {
        count(total, "line", "lines")
    } else {
        format!("lines {start}–{end}")
    };
    ToolOutput::ok(out, summary)
}

/// A large file read without a range: its outline and first lines.
fn opening(reading: &Reading, force: bool, total: usize) -> ToolOutput {
    let hash = reading.hash();
    let head = HEAD_LINES.min(total);
    let symbols = outline::outline(reading.path, reading.text);
    let ledger = reading.ledger;
    if !force
        && (symbols.is_none() || ledger.outline_sent(reading.path, hash).is_some())
        && let Some(earlier) = ledger.already_sent(reading.path, hash, 1, head)
    {
        let what = if symbols.is_some() {
            format!("the outline and lines 1-{head}")
        } else {
            format!("lines 1-{head}")
        };
        return unchanged(&what, reading.shown, earlier);
    }
    let lines = reading.lines();
    let page = numbered(&lines, 1, head);
    let head = page.end;
    let shown = reading.shown;
    let mut out = format!(
        "{shown} has {total} lines, so this is its outline and lines 1-{head}. Read what you need \
         next: `symbol` for one definition, `offset` and `limit` for a range, or `full: true` for \
         the whole file.\n\n"
    );
    match &symbols {
        Some(symbols) => {
            out.push_str(&format!("Outline:\n{}\n", outline::render(symbols)));
            ledger.record_outline(reading.path, hash);
        }
        None => out.push_str("(No outline for this kind of file: grep it, or read ranges.)\n\n"),
    }
    out.push_str(&page.text);
    out.push_str(&continuation(&page, head, total));
    ledger.record_read(reading.path, hash, 1, head);
    let summary = if symbols.is_some() {
        format!("outline · lines 1–{head}")
    } else {
        format!("lines 1–{head}")
    };
    ToolOutput::ok(out, summary)
}

fn outline_only(reading: &Reading, force: bool, total: usize) -> ToolOutput {
    let hash = reading.hash();
    let summary = format!("outline · {}", count(total, "line", "lines"));
    let Some(symbols) = outline::outline(reading.path, reading.text) else {
        return ToolOutput::ok(
            format!(
                "{} has {total} lines and no outline (no definitions found, or a kind of file \
                 outlines don't cover). Grep it, or read a range with offset and limit.",
                reading.shown
            ),
            summary,
        );
    };
    if !force && let Some(earlier) = reading.ledger.outline_sent(reading.path, hash) {
        return unchanged("the outline", reading.shown, earlier);
    }
    reading.ledger.record_outline(reading.path, hash);
    ToolOutput::ok(
        format!(
            "{} ({total} lines):\n{}",
            reading.shown,
            outline::render(&symbols)
        ),
        summary,
    )
}

fn symbol_read(reading: &Reading, name: &str, force: bool) -> ToolOutput {
    let shown = reading.shown;
    let Some(symbols) = outline::outline(reading.path, reading.text) else {
        return ToolOutput::error(format!(
            "{shown} has no outline, so symbols can't be found in it. Grep for `{name}` and read \
             the range around it."
        ));
    };
    let found = outline::find(&symbols, name);
    let Some(target) = found.first().copied() else {
        let names: Vec<&str> = symbols
            .iter()
            .filter(|s| s.level == 0)
            .take(MAX_SUGGESTED)
            .map(|s| s.name.as_str())
            .collect();
        return ToolOutput::error(format!(
            "No symbol `{name}` in {shown}. Its top-level symbols: {}. Members can be named \
             `Container::member` or `Container.member`; `mode: \"outline\"` lists them all.",
            names.join(", ")
        ));
    };
    let lines = reading.lines();
    let total = lines.len();
    let start = outline::preamble_start(&lines, target.start)
        .saturating_sub(CONTEXT_LINES)
        .max(1);
    let end = total.min(target.end + CONTEXT_LINES);
    let others = found[1..]
        .iter()
        .map(|s| describe(s))
        .collect::<Vec<_>>()
        .join(", ");
    let also = if others.is_empty() {
        String::new()
    } else {
        format!(" Also matching: {others}.")
    };

    // A huge symbol (a whole `impl` or class) opens like a large file.
    if end + 1 - start > LARGE_FILE_LINES {
        let members: Vec<Symbol> = symbols
            .iter()
            .filter(|s| s.start > target.start && s.end <= target.end && s.level > target.level)
            .map(|s| Symbol {
                level: s.level - target.level - 1,
                ..s.clone()
            })
            .collect();
        let page = numbered(&lines, start, start + HEAD_LINES - 1);
        let head_end = page.end;
        let mut out = format!(
            "{} spans {} lines, so this is its outline and lines {start}-{head_end}. Read a \
             member with `symbol` (e.g. `{}::member`) or a range with `offset` and `limit`.{also}\n\n",
            describe(target),
            target.end + 1 - target.start,
            target.name
        );
        if !members.is_empty() {
            out.push_str(&format!("Members:\n{}\n", outline::render(&members)));
        }
        out.push_str(&page.text);
        out.push_str(&continuation(&page, head_end, total));
        reading
            .ledger
            .record_read(reading.path, reading.hash(), start, head_end);
        return ToolOutput::ok(out, format!("{} · outline", target.name));
    }

    let hash = reading.hash();
    if !force && let Some(earlier) = reading.ledger.already_sent(reading.path, hash, start, end) {
        return unchanged(
            &format!("`{}` (lines {start}-{end})", target.name),
            shown,
            earlier,
        );
    }
    let mut out = format!(
        "{} in {shown}, lines {start}-{end}:{also}\n",
        describe(target)
    );
    let page = numbered(&lines, start, end);
    out.push_str(&page.text);
    out.push_str(&continuation(&page, end, total));
    let end = page.end;
    reading.ledger.record_read(reading.path, hash, start, end);
    ToolOutput::ok(out, format!("lines {start}–{end}"))
}

fn describe(symbol: &Symbol) -> String {
    format!(
        "{} {} ({}-{})",
        symbol.kind, symbol.name, symbol.start, symbol.end
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Rust file of `functions` 10-line functions, `f0` to `f{n-1}`.
    fn rust_file(functions: usize) -> String {
        (0..functions)
            .map(|i| {
                let body: String = (0..7)
                    .map(|j| format!("    let v{j} = {i} + {j};\n"))
                    .collect();
                format!("/// Function {i}.\nfn f{i}() {{\n{body}}}\n")
            })
            .collect()
    }

    fn request() -> Request<'static> {
        Request {
            offset: None,
            limit: None,
            mode: None,
            symbol: None,
            full: false,
            force: false,
        }
    }

    fn read_with(ledger: &ReadLedger, text: &str, request: &Request) -> ToolOutput {
        let reading = Reading {
            ledger,
            path: Path::new("/w/lib.rs"),
            shown: "lib.rs",
            text,
        };
        read(&reading, request, 2000)
    }

    #[test]
    fn large_files_open_as_outline_and_head() {
        let text = rust_file(100);
        let ledger = ReadLedger::default();
        let out = read_with(&ledger, &text, &request());
        assert_eq!(out.summary, "outline · lines 1–80");
        assert!(out.content.starts_with("lib.rs has 1000 lines"));
        assert!(out.content.contains("fn f99  992-1000"));
        assert!(out.content.contains("    80\t"));
        assert!(!out.content.contains("    81\t"));

        let full = read_with(
            &ledger,
            &text,
            &Request {
                full: true,
                ..request()
            },
        );
        assert_eq!(full.summary, "1000 lines");
        assert!(full.content.contains("  1000\t}"));

        let small = rust_file(10);
        let out = read_with(&ReadLedger::default(), &small, &request());
        assert_eq!(out.summary, "100 lines", "small files read whole");
    }

    #[test]
    fn symbols_read_one_definition_with_its_docs() {
        let text = rust_file(100);
        let ledger = ReadLedger::default();
        let out = read_with(
            &ledger,
            &text,
            &Request {
                symbol: Some("f42"),
                ..request()
            },
        );
        assert!(out.ok, "{}", out.content);
        // f42 is lines 422-430; its doc comment is 421, plus two lines of context.
        assert_eq!(out.summary, "lines 419–432");
        assert!(
            out.content
                .starts_with("fn f42 (422-430) in lib.rs, lines 419-432:")
        );
        assert!(out.content.contains("   421\t/// Function 42."));

        let missing = read_with(
            &ledger,
            &text,
            &Request {
                symbol: Some("nope"),
                ..request()
            },
        );
        assert!(!missing.ok);
        assert!(missing.content.contains("f0, f1, f2"));
    }

    #[test]
    fn re_reads_of_unchanged_ranges_are_skipped_unless_forced() {
        let text = rust_file(100);
        let ledger = ReadLedger::default();
        ledger.next_step();
        let ranged = Request {
            offset: Some(100),
            limit: Some(20),
            ..request()
        };
        assert_eq!(read_with(&ledger, &text, &ranged).summary, "lines 100–119");
        ledger.next_step();
        ledger.next_step();
        let again = read_with(
            &ledger,
            &text,
            &Request {
                offset: Some(105),
                limit: Some(5),
                ..request()
            },
        );
        assert_eq!(again.summary, "unchanged");
        assert!(
            again
                .content
                .contains("lines 105-109 of lib.rs at step 1 (2 steps ago)")
        );

        let forced = read_with(
            &ledger,
            &text,
            &Request {
                force: true,
                ..ranged
            },
        );
        assert_eq!(forced.summary, "lines 100–119");

        // The file changed: the read comes back in full.
        let changed = text.replacen("let v0 = 0", "let v0 = 9", 1);
        assert_eq!(
            read_with(&ledger, &changed, &ranged).summary,
            "lines 100–119"
        );

        let outline = Request {
            mode: Some(Mode::Outline),
            ..request()
        };
        assert_eq!(
            read_with(&ledger, &text, &outline).summary,
            "outline · 1000 lines"
        );
        assert_eq!(read_with(&ledger, &text, &outline).summary, "unchanged");
    }
}
