//! Spotting the local ports a process announces ("Local: http://localhost:5173/",
//! "listening on 127.0.0.1:3000"), so the UI can offer to open them.

use std::sync::LazyLock;

use regex::Regex;

/// Most ports remembered per process.
const MAX_PORTS: usize = 8;
/// Longest unfinished line carried into the next chunk.
const MAX_CARRY: usize = 512;

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")
        .expect("valid ANSI pattern")
});

static LOCAL_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\blocalhost|\b127\.0\.0\.1|\b0\.0\.0\.0|\[::1?\]):(\d{2,5})\b")
        .expect("valid address pattern")
});

static LISTENING_ON_PORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\blistening on port:? *(\d{2,5})\b").expect("valid port pattern")
});

/// Finds ports in output that arrives in arbitrary chunks.
#[derive(Default)]
pub struct PortScanner {
    /// The end of the last chunk after its final newline: a line still being printed.
    carry: String,
    found: Vec<u16>,
}

impl PortScanner {
    /// Scan the next chunk; returns ports not seen before.
    pub fn scan(&mut self, chunk: &str) -> Vec<u16> {
        let text = format!("{}{chunk}", self.carry);
        let (complete, rest) = text.rsplit_once('\n').unwrap_or(("", &text));
        self.carry = tail_chars(rest, MAX_CARRY);
        // Only complete lines, so a port split across chunks is seen whole.
        let mut new = Vec::new();
        for port in ports_in(complete) {
            if self.found.len() < MAX_PORTS && !self.found.contains(&port) {
                self.found.push(port);
                new.push(port);
            }
        }
        new
    }
}

fn ports_in(text: &str) -> Vec<u16> {
    let plain = ANSI.replace_all(text, "");
    LOCAL_ADDRESS
        .captures_iter(&plain)
        .chain(LISTENING_ON_PORT.captures_iter(&plain))
        .filter_map(|c| c[1].parse::<u16>().ok())
        .filter(|port| *port >= 80)
        .collect()
}

fn tail_chars(text: &str, max: usize) -> String {
    let skip = text.chars().count().saturating_sub(max);
    text.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_all(chunks: &[&str]) -> Vec<u16> {
        let mut scanner = PortScanner::default();
        chunks.iter().flat_map(|c| scanner.scan(c)).collect()
    }

    #[test]
    fn finds_local_urls_and_addresses() {
        assert_eq!(
            scan_all(&["  ➜  Local:   http://localhost:5173/\n"]),
            [5173]
        );
        assert_eq!(scan_all(&["Ready on http://127.0.0.1:3000\n"]), [3000]);
        assert_eq!(
            scan_all(&["Serving on 0.0.0.0:8080 and [::1]:8081\n"]),
            [8080, 8081]
        );
        assert_eq!(scan_all(&["Server listening on port 4000\n"]), [4000]);
    }

    #[test]
    fn sees_through_colors_and_chunk_boundaries() {
        // Vite prints the port in bold.
        assert_eq!(
            scan_all(&["Local: http://localhost:\x1b[1m5173\x1b[22m/\n"]),
            [5173]
        );
        assert_eq!(scan_all(&["http://local", "host:51", "73/\n"]), [5173]);
    }

    #[test]
    fn reports_each_port_once_and_ignores_noise() {
        assert_eq!(
            scan_all(&["localhost:3000\n", "again localhost:3000\n"]),
            [3000]
        );
        assert!(scan_all(&["took 3000ms\nport 22 open\nlocalhost:1\n"]).is_empty());
        assert!(scan_all(&["unfinished localhost:3000"]).is_empty());
    }
}
