//! What a page did while it loaded, folded from DevTools events: whether it
//! has loaded, the requests still open, and what went wrong on the way.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::cdp::Event;

/// How long the network must stay quiet before the page counts as settled.
pub(super) const QUIET: Duration = Duration::from_millis(500);
/// Problems kept of each kind; the rest are only counted.
const KEPT: usize = 10;
/// The longest a reported line gets.
const LINE_CHARS: usize = 200;

/// A request that never finished: `url` and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Failed {
    pub url: String,
    pub error: String,
}

pub(super) struct PageWatch {
    /// The main frame, once the navigation names it.
    main_frame: Option<String>,
    /// The main document's request, whose response status is kept.
    document: Option<String>,
    loaded: bool,
    /// Open requests by id, with their URLs.
    open: HashMap<String, String>,
    /// When a request last started or ended.
    last_change: Instant,
    pub status: Option<u16>,
    pub crashed: bool,
    console: Vec<String>,
    console_count: usize,
    failed: Vec<Failed>,
    failed_count: usize,
}

impl PageWatch {
    pub fn new(now: Instant) -> Self {
        Self {
            main_frame: None,
            document: None,
            loaded: false,
            open: HashMap::new(),
            last_change: now,
            status: None,
            crashed: false,
            console: Vec::new(),
            console_count: 0,
            failed: Vec::new(),
            failed_count: 0,
        }
    }

    /// Note the navigation `Page.navigate` started.
    pub fn navigating(&mut self, frame: Option<&str>, loader: Option<&str>) {
        self.main_frame = frame.map(str::to_owned);
        self.document = loader.map(str::to_owned);
    }

    pub fn observe(&mut self, event: &Event, now: Instant) {
        let p = &event.params;
        let text = |key: &str| p[key].as_str().unwrap_or_default();
        match event.method.as_str() {
            "Page.loadEventFired" => self.loaded = true,
            // A reload (a dev server's, say) starts the wait for load over.
            "Page.frameStartedLoading" if self.is_main_frame(text("frameId")) => {
                self.loaded = false;
            }
            "Network.requestWillBeSent" => {
                // Streams that stay open by design would never let the page settle.
                if text("type") != "EventSource" {
                    let url = p["request"]["url"].as_str().unwrap_or_default();
                    self.open
                        .insert(text("requestId").to_owned(), url.to_owned());
                    self.last_change = now;
                }
            }
            "Network.loadingFinished" | "Network.requestServedFromMemoryCache" => {
                self.close(text("requestId"), now);
            }
            "Network.loadingFailed" => {
                let url = self.close(text("requestId"), now);
                let error = text("errorText");
                // Cancelled loads (a reload, a navigation away) aren't failures.
                if !p["canceled"].as_bool().unwrap_or(false) && error != "net::ERR_ABORTED" {
                    self.failed_count += 1;
                    if self.failed.len() < KEPT {
                        let error = match p["blockedReason"].as_str() {
                            Some(reason) => format!("{error}, blocked: {reason}"),
                            None => error.to_owned(),
                        };
                        self.failed.push(Failed {
                            url: url.unwrap_or_default(),
                            error,
                        });
                    }
                }
            }
            "Network.responseReceived" if self.document.as_deref() == Some(text("requestId")) => {
                self.status = p["response"]["status"]
                    .as_u64()
                    .and_then(|s| u16::try_from(s).ok());
            }
            "Runtime.consoleAPICalled" if matches!(text("type"), "error" | "assert") => {
                let args = p["args"].as_array().map(Vec::as_slice).unwrap_or_default();
                let line = args.iter().map(remote_text).collect::<Vec<_>>().join(" ");
                self.console_error(line);
            }
            "Runtime.exceptionThrown" => {
                let details = &p["exceptionDetails"];
                let line = details["exception"]["description"]
                    .as_str()
                    .or_else(|| details["text"].as_str())
                    .unwrap_or("Uncaught exception");
                self.console_error(line.to_owned());
            }
            "Inspector.targetCrashed" | "Target.targetCrashed" => self.crashed = true,
            _ => {}
        }
    }

    fn is_main_frame(&self, frame: &str) -> bool {
        self.main_frame.as_deref() == Some(frame)
    }

    fn close(&mut self, request: &str, now: Instant) -> Option<String> {
        let url = self.open.remove(request)?;
        self.last_change = now;
        Some(url)
    }

    fn console_error(&mut self, line: String) {
        self.console_count += 1;
        if self.console.len() < KEPT {
            self.console.push(line);
        }
    }

    /// Loaded, with no request open for `QUIET`.
    pub fn settled(&self, now: Instant) -> bool {
        self.loaded && self.open.is_empty() && now.duration_since(self.last_change) >= QUIET
    }

    /// When the page will have settled if nothing changes, if it can.
    pub fn settles_at(&self) -> Option<Instant> {
        (self.loaded && self.open.is_empty()).then(|| self.last_change + QUIET)
    }

    pub fn open_requests(&self) -> usize {
        self.open.len()
    }

    /// Lines for the tool result: failed requests and console errors, at
    /// most `limit` of each. `loopback_only` pages can't reach the internet,
    /// which explains any request to it that failed.
    pub fn problems(&self, limit: usize, loopback_only: bool) -> Vec<String> {
        let mut lines = Vec::new();
        if self.failed_count > 0 {
            lines.push(heading("Failed requests", self.failed_count));
            lines.extend(
                self.failed
                    .iter()
                    .take(limit)
                    .map(|f| bullet(&format!("{} ({})", f.url, f.error))),
            );
            lines.extend(more(self.failed_count, limit));
            if loopback_only && self.failed.iter().any(|f| !is_loopback_url(&f.url)) {
                lines.push(
                    "Local pages can't reach the internet, so scripts, styles and fonts from a \
                     CDN don't load. Put them in the project instead."
                        .into(),
                );
            }
        }
        if self.console_count > 0 {
            lines.push(heading("Console errors", self.console_count));
            lines.extend(self.console.iter().take(limit).map(|l| bullet(l)));
            lines.extend(more(self.console_count, limit));
        }
        lines
    }
}

fn heading(what: &str, count: usize) -> String {
    format!("{what} ({count}):")
}

fn more(count: usize, shown: usize) -> Option<String> {
    (count > shown).then(|| format!("- and {} more", count - shown))
}

/// `- ` and the first line of `text`, cut to `LINE_CHARS`.
fn bullet(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    match line.char_indices().nth(LINE_CHARS) {
        Some((cut, _)) => format!("- {}…", &line[..cut]),
        None => format!("- {line}"),
    }
}

/// A console argument as text: strings as they are, objects by description.
fn remote_text(arg: &Value) -> String {
    match &arg["value"] {
        Value::String(s) => s.clone(),
        Value::Null => arg["description"]
            .as_str()
            .or_else(|| arg["unserializableValue"].as_str())
            .unwrap_or_default()
            .to_owned(),
        other => other.to_string(),
    }
}

fn is_loopback_url(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return true; // data:, blob: and the like never leave the machine
    };
    let Some(host) = url.host_str() else {
        return true;
    };
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback() || ip.is_unspecified(),
        Err(_) => host == "localhost" || host.ends_with(".localhost"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(method: &str, params: Value) -> Event {
        Event {
            method: method.into(),
            params,
        }
    }

    fn request(id: &str, kind: &str, url: &str) -> Event {
        let params = json!({"requestId": id, "type": kind, "request": {"url": url}});
        event("Network.requestWillBeSent", params)
    }

    #[test]
    fn settles_after_load_and_a_quiet_network() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut watch = PageWatch::new(start);
        watch.navigating(Some("main"), Some("doc"));
        watch.observe(&request("doc", "Document", "http://localhost:5173/"), at(0));
        watch.observe(
            &event(
                "Network.responseReceived",
                json!({"requestId": "doc", "response": {"status": 200}}),
            ),
            at(10),
        );
        watch.observe(
            &event("Network.loadingFinished", json!({"requestId": "doc"})),
            at(20),
        );
        let sse = request("sse", "EventSource", "http://localhost:5173/events");
        watch.observe(&sse, at(25));
        watch.observe(
            &request("api", "Fetch", "http://localhost:5173/api"),
            at(30),
        );
        watch.observe(&event("Page.loadEventFired", json!({})), at(40));
        assert!(!watch.settled(at(2000)), "a fetch is still open");
        assert_eq!(watch.settles_at(), None);
        assert_eq!(watch.open_requests(), 1);

        watch.observe(
            &event("Network.loadingFinished", json!({"requestId": "api"})),
            at(1500),
        );
        assert_eq!(watch.settles_at(), Some(at(2000)));
        assert!(!watch.settled(at(1900)));
        assert!(watch.settled(at(2000)));
        assert_eq!(watch.status, Some(200));

        // The dev server reloads the page: wait for its load again.
        watch.observe(
            &event("Page.frameStartedLoading", json!({"frameId": "child"})),
            at(2100),
        );
        assert!(watch.settled(at(2100)));
        watch.observe(
            &event("Page.frameStartedLoading", json!({"frameId": "main"})),
            at(2100),
        );
        assert!(!watch.settled(at(3000)));
    }

    #[test]
    fn reports_failed_requests_and_console_errors() {
        let now = Instant::now();
        let mut watch = PageWatch::new(now);
        for (id, url) in [
            (
                "1",
                "https://unpkg.com/react@18.3.1/umd/react.production.min.js",
            ),
            ("2", "http://127.0.0.1:4000/app.js"),
            ("3", "http://127.0.0.1:4000/reload.js"),
        ] {
            watch.observe(&request(id, "Script", url), now);
        }
        watch.observe(
            &event(
                "Network.loadingFailed",
                json!({"requestId": "1", "errorText": "net::ERR_NAME_NOT_RESOLVED"}),
            ),
            now,
        );
        let blocked = json!({
            "requestId": "2",
            "errorText": "net::ERR_BLOCKED_BY_CLIENT",
            "blockedReason": "inspector",
        });
        watch.observe(&event("Network.loadingFailed", blocked), now);
        watch.observe(
            &event(
                "Network.loadingFailed",
                json!({"requestId": "3", "errorText": "net::ERR_ABORTED", "canceled": true}),
            ),
            now,
        );
        watch.observe(
            &event(
                "Runtime.consoleAPICalled",
                json!({"type": "log", "args": [{"type": "string", "value": "hello"}]}),
            ),
            now,
        );
        let logged = json!({"type": "error", "args": [
            {"type": "string", "value": "Failed:"},
            {"type": "number", "value": 42},
            {"type": "object", "description": "Error: boom\n    at x.js:1"},
        ]});
        watch.observe(&event("Runtime.consoleAPICalled", logged), now);
        let thrown = json!({"exceptionDetails": {
            "text": "Uncaught",
            "exception": {"description": "ReferenceError: React is not defined\n    at page.html:3"},
        }});
        for _ in 0..3 {
            watch.observe(&event("Runtime.exceptionThrown", thrown.clone()), now);
        }
        assert_eq!(
            watch.problems(2, true),
            [
                "Failed requests (2):",
                "- https://unpkg.com/react@18.3.1/umd/react.production.min.js (net::ERR_NAME_NOT_RESOLVED)",
                "- http://127.0.0.1:4000/app.js (net::ERR_BLOCKED_BY_CLIENT, blocked: inspector)",
                "Local pages can't reach the internet, so scripts, styles and fonts from a CDN \
                 don't load. Put them in the project instead.",
                "Console errors (4):",
                "- Failed: 42 Error: boom",
                "- ReferenceError: React is not defined",
                "- and 2 more",
            ]
        );
        assert_eq!(
            watch.problems(2, false).len(),
            7,
            "remote pages may reach the internet"
        );
    }

    #[test]
    fn long_lines_are_cut() {
        let line = bullet(&"x".repeat(500));
        assert_eq!(line.chars().count(), 2 + LINE_CHARS + 1);
        assert!(is_loopback_url("http://app.localhost:3000/x"));
        assert!(is_loopback_url("data:text/plain,hi"));
        assert!(!is_loopback_url("https://fonts.gstatic.com/x.woff2"));
    }
}
