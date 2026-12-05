//! Screenshots of anything that renders (a dev server, a local HTML file, an
//! HTML artifact), taken with a headless Chromium browser and saved as session
//! artifacts. The model sees each screenshot too, so it can check its work.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;

use super::page_server::{PageServer, Root};
use super::{Access, CallView, ModelImage, Tool, ToolContext, ToolOutput, parse_input};
use crate::assets;
use crate::protocol::ARTIFACT_PREFIX;

const DEFAULT_WIDTH: u32 = 1280;
const DEFAULT_HEIGHT: u32 = 800;
const MAX_WIDTH: u32 = 3840;
const MAX_HEIGHT: u32 = 12_000;
/// How long the page may run scripts before the capture (virtual time).
const SCRIPT_BUDGET_MS: u32 = 5_000;
const RENDER_TIMEOUT: Duration = Duration::from_secs(60);

/// Chromium-based browsers that support `--headless --screenshot`, most common first.
const BROWSERS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
];

pub struct Screenshot;

#[derive(Deserialize)]
struct ScreenshotInput {
    target: String,
    width: Option<u32>,
    height: Option<u32>,
    scale: Option<u32>,
    #[serde(default)]
    dark: bool,
    name: Option<String>,
}

/// Where a target lives, which decides whether taking it needs permission.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// A file in the worktree, or an `artifact:` one.
    File(String),
    /// A page served on this machine, such as a dev server.
    Loopback(String),
    /// A page on the internet. Loading it sends requests out, so it asks.
    Remote(String),
    /// Any other scheme. `file:` would read anything on the disk, and
    /// `data:`, `chrome:` and the like aren't needed.
    Refused(String),
}

impl Target {
    fn parse(raw: &str) -> Self {
        let raw = raw.trim();
        if raw.starts_with(ARTIFACT_PREFIX) {
            return Self::File(raw.to_owned());
        }
        if is_local_host(raw) {
            return Self::Loopback(format!("http://{raw}"));
        }
        match scheme(raw) {
            None => Self::File(raw.to_owned()),
            Some(scheme) if scheme == "http" || scheme == "https" => {
                let host = raw.split_once("://").map_or("", |(_, rest)| rest);
                if is_local_host(host) {
                    Self::Loopback(raw.to_owned())
                } else {
                    Self::Remote(raw.to_owned())
                }
            }
            Some(_) => Self::Refused(raw.to_owned()),
        }
    }
}

/// The URL scheme `raw` starts with, lowercased, if it has one.
fn scheme(raw: &str) -> Option<String> {
    let (scheme, _) = raw.split_once(':')?;
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    valid.then(|| scheme.to_ascii_lowercase())
}

fn is_local_host(rest: &str) -> bool {
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(h, _)| h)
        .to_ascii_lowercase();
    LOOPBACK_HOSTS.contains(&host.as_str()) || host.ends_with(".localhost")
}

const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "0.0.0.0", "[::1]"];

/// Chrome resolves no host name but these, and connects to no address but
/// these (it applies the rules to IP literals too), so a local page's
/// scripts can't send what they read anywhere else. Images, `fetch` and
/// WebSockets to other addresses all fail (see the tests).
const LOOPBACK_ONLY: &str = "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, \
     EXCLUDE *.localhost, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE 0.0.0.0";

#[async_trait]
impl Tool for Screenshot {
    fn name(&self) -> &'static str {
        "screenshot"
    }
    fn description(&self) -> &'static str {
        "Take a screenshot of something that renders and save it as a session artifact under \
         `artifact:screenshots/`. `target` is a URL (e.g. a dev server at http://localhost:5173/page), \
         a file in the working directory (e.g. dist/index.html) or an `artifact:` HTML file. You see the \
         image in the result, so use it to check your work. Use it at milestones and when you finish \
         anything visual; for UI changes, capture before and after. Set height higher to capture more \
         of a long page, `dark` for dark mode, and `scale: 2` for a crisp retina image."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "target": {"type": "string", "description": "URL, worktree file path, or artifact: path"},
                "width": {"type": "integer", "description": "Viewport width in CSS pixels (default 1280)"},
                "height": {"type": "integer", "description": "Viewport height in CSS pixels (default 800)"},
                "scale": {"type": "integer", "description": "Device pixel ratio, 1 or 2 (default 1)"},
                "dark": {"type": "boolean", "description": "Render with prefers-color-scheme: dark"},
                "name": {"type": "string", "description": "Short name for the file, e.g. settings-page"}
            },
            "required": ["target"]
        })
    }
    fn access(&self, input: &Value) -> Access {
        match Target::parse(input["target"].as_str().unwrap_or_default()) {
            // Refused ones fail in `run` without doing anything.
            Target::File(_) | Target::Loopback(_) | Target::Refused(_) => Access::Read,
            Target::Remote(_) => Access::Execute,
        }
    }
    fn view(&self, input: &Value) -> CallView {
        let target = input["target"].as_str().unwrap_or_default();
        let short = target
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        CallView {
            title: format!("Screenshot {short}"),
            detail: Some(target.to_owned()),
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: ScreenshotInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(browser) = find_browser() else {
            return ToolOutput::error(
                "No Chromium-based browser found (Chrome, Chromium, Brave or Edge). Install one, or take \
                 the screenshot with bash, e.g. `npx playwright screenshot <url> $MUON_ARTIFACTS/shot.png`.",
            );
        };
        let target = Target::parse(&input.target);
        // The server is kept until the capture is done.
        let (url, _server, found_at) = match page(&target, ctx).await {
            Ok(page) => page,
            Err(e) => return e,
        };
        let out = match next_artifact_path(ctx, input.name.as_deref().unwrap_or(&input.target)) {
            Ok(path) => path,
            Err(e) => return e,
        };
        let (width, height) = (
            input.width.unwrap_or(DEFAULT_WIDTH).clamp(200, MAX_WIDTH),
            input
                .height
                .unwrap_or(DEFAULT_HEIGHT)
                .clamp(200, MAX_HEIGHT),
        );
        let scale = input.scale.unwrap_or(1).clamp(1, 2);

        let page = Page {
            url: &url,
            loopback_only: !matches!(target, Target::Remote(_)),
            size: (width, height, scale),
            dark: input.dark,
        };
        if let Err(message) = capture(&browser, &page, &out, ctx).await {
            return ToolOutput::error(message);
        }

        let shown = ctx.display(&out);
        let summary = format!("{width}×{height}");
        let what = match (&target, found_at) {
            (Target::File(path), Some(found)) => format!("{found} (there's no {path})"),
            (Target::File(path), None) => path.clone(),
            _ => url.clone(),
        };
        let mut output = ToolOutput::ok(format!("Saved {shown} ({summary}) of {what}"), summary)
            .with_images(vec![shown]);
        if let Some(base64) = assets::read_for_model(&out).await {
            output = output.with_image_for_model(ModelImage {
                media_type: "image/png",
                base64,
            });
        }
        output
    }
}

fn find_browser() -> Option<PathBuf> {
    BROWSERS
        .iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
}

/// The URL to load, and for a file the server that serves it and, if the
/// agent dropped an artifact's folder, where it was found. Files are served
/// over loopback HTTP rather than opened as `file://` URLs, which could load
/// any file on the disk (see `page_server`).
async fn page(
    target: &Target,
    ctx: &ToolContext,
) -> Result<(String, Option<PageServer>, Option<String>), ToolOutput> {
    let path = match target {
        Target::Loopback(url) | Target::Remote(url) => return Ok((url.clone(), None, None)),
        Target::Refused(raw) => {
            return Err(ToolOutput::error(format!(
                "Can't screenshot {raw}. Use a file in the working directory, an artifact: file, \
                 or an http(s) URL."
            )));
        }
        Target::File(path) => path,
    };
    let (resolved, found_at) = ctx.resolve_for_read(path)?;
    if !resolved.is_file() {
        return Err(ToolOutput::error(format!("{path} doesn't exist.")));
    }
    let shown = ctx.display(&resolved);
    let (root, relative) = match shown.strip_prefix(ARTIFACT_PREFIX) {
        Some(relative) => (Root::Artifacts, relative.to_owned()),
        None => (Root::Worktree, shown),
    };
    let server = PageServer::start(ctx.roots.clone(), root)
        .await
        .map_err(|e| ToolOutput::error(format!("Cannot serve {path} to the browser: {e}")))?;
    Ok((server.url(&relative), Some(server), found_at))
}

/// `artifact:screenshots/<name>.png`, numbered if taken.
fn next_artifact_path(ctx: &ToolContext, hint: &str) -> Result<PathBuf, ToolOutput> {
    let base = file_stem(hint);
    for n in 1.. {
        let name = if n == 1 {
            format!("{base}.png")
        } else {
            format!("{base}-{n}.png")
        };
        let path = ctx.resolve(&format!("artifact:screenshots/{name}"))?;
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| {
                    ToolOutput::error(format!("Cannot create {}: {e}", dir.display()))
                })?;
            }
            return Ok(path);
        }
    }
    unreachable!("an unbounded range always yields")
}

/// A short, file-safe name from a hint like `http://localhost:5173/settings`.
fn file_stem(hint: &str) -> String {
    let hint = hint
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_start_matches("artifact:");
    let words: Vec<String> = hint
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "html")
        .take(6)
        .map(str::to_ascii_lowercase)
        .collect();
    if words.is_empty() {
        "screenshot".into()
    } else {
        words.join("-")
    }
}

/// What to capture and how.
struct Page<'a> {
    url: &'a str,
    /// Keep the browser from reaching anything but this machine.
    loopback_only: bool,
    /// Width, height and device scale.
    size: (u32, u32, u32),
    dark: bool,
}

async fn capture(
    browser: &PathBuf,
    page: &Page<'_>,
    out: &std::path::Path,
    ctx: &ToolContext,
) -> Result<(), String> {
    let (width, height, scale) = page.size;
    let url = page.url;
    // A throwaway profile keeps runs independent of the user's browser.
    let profile =
        std::env::temp_dir().join(format!("muon-browser-{}", uuid::Uuid::new_v4().simple()));
    let mut command = Command::new(browser);
    crate::child_env::scrub(command.as_std_mut());
    command
        .args([
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--mute-audio",
        ])
        .args(page.loopback_only.then_some(LOOPBACK_ONLY))
        // WebRTC can reach out over UDP without the resolver; this turns it off.
        .args(
            page.loopback_only
                .then_some("--force-webrtc-ip-handling-policy=disable_non_proxied_udp"),
        )
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--window-size={width},{height}"))
        .arg(format!("--force-device-scale-factor={scale}"))
        .arg(format!("--virtual-time-budget={SCRIPT_BUDGET_MS}"))
        .arg(format!("--screenshot={}", out.display()))
        .args(page.dark.then_some("--force-dark-mode"))
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command
        .spawn()
        .map_err(|e| format!("Cannot start the browser: {e}"))?;

    let result = tokio::select! {
        output = child.wait_with_output() => match output {
            Ok(_) if out.exists() => Ok(()),
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let reason = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output");
                Err(format!("The browser didn't produce a screenshot of {url} ({reason})."))
            }
            Err(e) => Err(format!("The browser failed: {e}")),
        },
        _ = tokio::time::sleep(RENDER_TIMEOUT) => Err(format!("Rendering {url} took longer than {}s.", RENDER_TIMEOUT.as_secs())),
        _ = ctx.cancel.cancelled() => Err("Cancelled.".into()),
    };
    let _ = std::fs::remove_dir_all(&profile);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_files_loopback_pages_or_asked_for() {
        let access = |target: &str| Screenshot.access(&json!({ "target": target }));
        let cases = [
            (
                "localhost:5173/settings",
                Target::Loopback("http://localhost:5173/settings".into()),
            ),
            (
                "http://127.0.0.1:3000",
                Target::Loopback("http://127.0.0.1:3000".into()),
            ),
            (
                "HTTP://LOCALHOST:3000",
                Target::Loopback("HTTP://LOCALHOST:3000".into()),
            ),
            (
                "http://[::1]:8080/x",
                Target::Loopback("http://[::1]:8080/x".into()),
            ),
            (
                "http://app.localhost",
                Target::Loopback("http://app.localhost".into()),
            ),
            ("dist/index.html", Target::File("dist/index.html".into())),
            (
                "artifact:mock.html",
                Target::File("artifact:mock.html".into()),
            ),
            (
                "https://example.com",
                Target::Remote("https://example.com".into()),
            ),
            (
                "http://localhost.evil.com",
                Target::Remote("http://localhost.evil.com".into()),
            ),
            (
                "http://localhost@evil.com/",
                Target::Remote("http://localhost@evil.com/".into()),
            ),
        ];
        for (raw, target) in cases {
            assert_eq!(Target::parse(raw), target, "{raw}");
        }
        for raw in [
            "file:///Users/me/.muon/config.json",
            "FILE:///etc/passwd",
            "data:text/html,<p>x</p>",
            "view-source:http://localhost:3000",
            "chrome://settings",
            "javascript:alert(1)",
        ] {
            assert_eq!(Target::parse(raw), Target::Refused(raw.into()), "{raw}");
            assert_eq!(access(raw), Access::Read, "fails without doing anything");
        }
        assert_eq!(access("https://example.com"), Access::Execute);
        assert_eq!(access("localhost:3000"), Access::Read);
    }

    #[tokio::test]
    async fn other_schemes_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Screenshot
            .run(json!({"target": "file:///etc/passwd"}), &ctx)
            .await;
        assert!(!out.ok);
        assert!(out.content.contains("Can't screenshot"), "{}", out.content);
    }

    #[test]
    fn file_names_come_from_the_target() {
        assert_eq!(
            file_stem("http://localhost:5173/settings"),
            "localhost-5173-settings"
        );
        assert_eq!(file_stem("artifact:mockup.html"), "mockup");
        assert_eq!(file_stem("///"), "screenshot");
    }

    /// A server that records the paths requested of it.
    async fn beacon(ip: std::net::IpAddr) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind((ip, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0u8; 1024];
                let read = stream.read(&mut request).await.unwrap_or(0);
                let line = String::from_utf8_lossy(&request[..read]);
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                seen.lock().unwrap().push(path);
                let _ = stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });
        (port, hits)
    }

    /// This machine's address on its network, if it has one.
    fn network_address() -> Option<std::net::IpAddr> {
        // Connecting a UDP socket sends nothing; it only picks a route.
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        let ip = socket.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
    }

    #[tokio::test]
    async fn local_pages_reach_only_this_machine_and_their_root() {
        if find_browser().is_none() {
            return;
        }
        let loopback = std::net::IpAddr::from([127, 0, 0, 1]);
        let (port, hits) = beacon(loopback).await;
        let outside = tempfile::tempdir().unwrap();
        // Reports itself if a page manages to frame it.
        let secret = outside.path().join("secret.html");
        std::fs::write(
            &secret,
            format!("<img src='http://127.0.0.1:{port}/framed-from-disk'>"),
        )
        .unwrap();
        let remote = match network_address() {
            Some(ip) => Some((ip, beacon(ip).await)),
            None => None,
        };
        let remote_img = remote.as_ref().map_or(String::new(), |(ip, (port, _))| {
            format!("<img src='http://{ip}:{port}/left-the-machine'>")
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("page.html"),
            format!(
                "<img src='http://127.0.0.1:{port}/loopback'>{remote_img}\
                 <iframe src='file://{}'></iframe>",
                secret.display()
            ),
        )
        .unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Screenshot
            .run(
                json!({"target": "page.html", "width": 400, "height": 300}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(*hits.lock().unwrap(), ["/loopback"]);
        if let Some((_, (_, remote_hits))) = remote {
            assert!(remote_hits.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn captures_a_local_html_file_as_an_artifact() {
        if find_browser().is_none() {
            return; // No browser on this machine; the pure tests above still run.
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("page.html"),
            "<h1 style='font:40px sans-serif'>Hello</h1>",
        )
        .unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Screenshot
            .run(
                json!({"target": "page.html", "width": 400, "height": 300}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(out.images, vec!["artifact:screenshots/page.png"]);
        assert_eq!(out.summary, "400×300");
        assert!(out.image_for_model.is_some());
    }
}
