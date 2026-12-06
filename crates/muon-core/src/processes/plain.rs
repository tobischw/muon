//! Terminal output as plain text, for models. Process output is kept raw
//! for the user's terminal view, colors and all; what an agent reads drops
//! the escape sequences (they cost tokens and mean nothing as text) and
//! resolves carriage returns and backspaces the way a terminal shows them,
//! so a progress bar reads as its last state rather than every frame.

/// `text` without escape sequences or control characters (tabs and
/// newlines stay), with overwritten line content resolved.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = String::new();
    // A carriage return clears the line once something is written over it;
    // one followed by a newline (or nothing) leaves the line as it was.
    let mut returned = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => skip_escape(&mut chars),
            '\n' => {
                out.push_str(&line);
                out.push('\n');
                line.clear();
                returned = false;
            }
            '\r' => returned = true,
            '\x08' => {
                line.pop();
            }
            '\t' => write(&mut line, &mut returned, c),
            c if c.is_control() => {}
            c => write(&mut line, &mut returned, c),
        }
    }
    out.push_str(&line);
    out
}

fn write(line: &mut String, returned: &mut bool, c: char) {
    if std::mem::take(returned) {
        line.clear();
    }
    line.push(c);
}

/// Skip one escape sequence, the ESC already read.
fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        // CSI: parameters and intermediates, then one final byte (colors, cursor moves).
        Some('[') => {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
        // Strings ended by BEL or ST (ESC \): OSC (titles, links), DCS, SOS, PM, APC.
        Some(']' | 'P' | 'X' | '^' | '_') => {
            while let Some(c) = chars.next() {
                if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                    break;
                }
            }
        }
        // Character set designations take one more character.
        Some('(' | ')' | '*' | '+' | '-' | '.' | '/' | '#' | '%') => {
            chars.next();
        }
        // Anything else is a two-character sequence.
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_styles_are_dropped() {
        assert_eq!(
            plain("\x1b[1;31merror\x1b[0m: \x1b[38;2;10;20;30mbad\x1b[m\n"),
            "error: bad\n"
        );
    }

    #[test]
    fn titles_links_and_charsets_are_dropped() {
        let link = "\x1b]8;;https://example.com\x1b\\site\x1b]8;;\x1b\\";
        assert_eq!(
            plain(&format!("\x1b]0;title\x07{link} \x1b(Bok")),
            "site ok"
        );
    }

    #[test]
    fn progress_bars_read_as_their_last_state() {
        assert_eq!(
            plain("[#  ] 10%\r[## ] 60%\r[###] 100%\ndone\n"),
            "[###] 100%\ndone\n"
        );
        assert_eq!(plain("\r\x1b[Kbuilding\r\x1b[Kbuilt\n"), "built\n");
    }

    #[test]
    fn terminal_line_endings_and_trailing_returns_keep_the_line() {
        assert_eq!(plain("one\r\ntwo\r\n"), "one\ntwo\n");
        assert_eq!(plain("waiting…\r"), "waiting…");
    }

    #[test]
    fn backspaces_erase_and_other_controls_vanish() {
        assert_eq!(plain("ab\x08c\x07\td"), "ac\td");
        assert_eq!(plain("^C\x08\x08"), "");
    }
}
