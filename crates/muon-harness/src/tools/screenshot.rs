//! Screenshots of anything that renders (a dev server, a local HTML file, an
//! HTML artifact), taken with a headless Chromium browser and saved as session
//! artifacts. The model sees each screenshot too, so it can check its work.

mod blank;
mod browser;
mod capture;
mod cdp;
mod watch;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::page_server::{PageServer, Root};
use super::{Access, CallView, ModelImage, Tool, ToolContext, ToolOutput, parse_input};
use crate::assets;
use crate::protocol::ARTIFACT_PREFIX;
use capture::{Page, Shot};

const DEFAULT_WIDTH: u32 = 1280;
const DEFAULT_HEIGHT: u32 = 800;
const MAX_WIDTH: u32 = 3840;
const MAX_HEIGHT: u32 = 12_000;
/// The most a whole capture may take, from starting the browser to closing it.
const RENDER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a dev server that refuses connections gets to start listening.
const LISTEN_WAIT: Duration = Duration::from_secs(5);
/// Problems listed in a result, of each kind; more for a blank page, which
/// they may explain.
const PROBLEMS_SHOWN: usize = 3;
const PROBLEMS_SHOWN_BLANK: usize = 6;

/// Chromium-based browsers with headless mode and DevTools, most common first.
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

        if let Target::Loopback(url) = &target {
            let listening = tokio::select! {
                listening = wait_until_listening(url) => listening,
                _ = ctx.cancel.cancelled() => return ToolOutput::error("Cancelled."),
            };
            if let Err(message) = listening {
                return ToolOutput::error(message);
            }
        }
        let page = Page {
            url: &url,
            loopback_only: !matches!(target, Target::Remote(_)),
            size: (width, height, scale),
            dark: input.dark,
        };
        let capture = tokio::time::timeout(RENDER_TIMEOUT, capture::capture(&browser, &page));
        let shot = tokio::select! {
            shot = capture => match shot {
                Ok(Ok(shot)) => shot,
                Ok(Err(message)) => return ToolOutput::error(message),
                Err(_) => return ToolOutput::error(format!(
                    "Rendering {url} took longer than {}s.",
                    RENDER_TIMEOUT.as_secs()
                )),
            },
            _ = ctx.cancel.cancelled() => return ToolOutput::error("Cancelled."),
        };
        if let Err(e) = tokio::fs::write(&out, &shot.png).await {
            return ToolOutput::error(format!("Cannot save the screenshot: {e}"));
        }

        let shown = ctx.display(&out);
        let what = match (&target, found_at) {
            (Target::File(path), Some(found)) => format!("{found} (there's no {path})"),
            (Target::File(path), None) => path.clone(),
            _ => url.clone(),
        };
        let size = format!("{width}×{height}");
        let summary = match shot.blank {
            // The UI reads this ending to show the note rather than the image
            // (`src/features/chat/items/media/screenshots.ts`).
            Some(_) => format!("{size} · blank"),
            None => size.clone(),
        };
        let content = report(
            &shot,
            &format!("Saved {shown} ({size}) of {what}"),
            matches!(target, Target::Loopback(_)),
            page.loopback_only,
        );
        let mut output = ToolOutput::ok(content, summary).with_images(vec![shown]);
        // A blank image goes to the model too: the note says what it is, and
        // a page that is meant to be nearly empty can be told apart by eye.
        if let Some(base64) = assets::read_for_model(&out).await {
            output = output.with_image_for_model(ModelImage {
                media_type: "image/png",
                base64,
            });
        }
        output
    }
}

/// The tool result: a note first if the page was blank, then what was saved,
/// then anything that went wrong while the page loaded.
fn report(shot: &Shot, saved: &str, dev_server: bool, loopback_only: bool) -> String {
    let mut lines = Vec::new();
    if let Some(color) = shot.blank {
        let secs = shot.waited.as_secs().max(1);
        let why = if dev_server {
            "The dev server may still be starting, or the page may need JavaScript that failed."
        } else {
            "The page may need JavaScript that failed, or files it couldn't load."
        };
        lines.push(format!(
            "The page rendered blank: nothing had drawn after {secs} s (the image is all {}). {why}",
            blank::hex(color)
        ));
    }
    lines.push(saved.to_owned());
    if let Some(open) = shot.unsettled {
        let secs = capture::SETTLE.as_secs();
        let open = match open {
            0 => String::new(),
            1 => " (1 request open)".to_owned(),
            n => format!(" ({n} requests open)"),
        };
        lines.push(format!(
            "The page was still loading after {secs} s{open}; this is how it looked then."
        ));
    }
    if let Some(status) = shot.watch.status.filter(|s| *s >= 400) {
        lines.push(format!("The page answered HTTP {status}."));
    }
    let limit = if shot.blank.is_some() {
        PROBLEMS_SHOWN_BLANK
    } else {
        PROBLEMS_SHOWN
    };
    lines.extend(shot.watch.problems(limit, loopback_only));
    lines.join("\n")
}

/// Wait for something to listen at a dev server's address, so a server
/// that is still starting gets a moment rather than an error page.
async fn wait_until_listening(url: &str) -> Result<(), String> {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return Ok(()); // the browser reports what's wrong with it
    };
    let (Some(host), Some(port)) = (parsed.host_str(), parsed.port_or_known_default()) else {
        return Ok(());
    };
    let address = host.trim_matches(['[', ']']);
    // The system resolver may not know `*.localhost`; Chrome sends it to loopback.
    let address = if address.ends_with(".localhost") {
        "localhost"
    } else {
        address
    };
    let deadline = Instant::now() + LISTEN_WAIT;
    loop {
        match tokio::net::TcpStream::connect((address, port)).await {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "Nothing is listening on {host}:{port} yet. Start the dev server (or check \
                         its port), then take the screenshot again."
                    ));
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // Listening, or failing in a way the browser explains better.
            _ => return Ok(()),
        }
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
        if no_browser() {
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
        if no_browser() {
            return;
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

    /// Browser tests skip (and say so) on machines without one, like CI.
    fn no_browser() -> bool {
        let missing = find_browser().is_none();
        if missing {
            eprintln!("skipped: no Chromium-based browser found");
        }
        missing
    }

    /// A route of the test server: path, content type, body, and how long to
    /// wait before answering.
    type Route = (&'static str, &'static str, String, Duration);

    const NOT_FOUND: &str =
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    /// Serve `routes` over HTTP from `listener`, one request per connection.
    fn serve(listener: tokio::net::TcpListener, routes: Vec<Route>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let routes = std::sync::Arc::new(routes);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let read = stream.read(&mut request).await.unwrap_or(0);
                    let line = String::from_utf8_lossy(&request[..read]);
                    let path = line.split_whitespace().nth(1).unwrap_or_default();
                    let response = match routes.iter().find(|(p, ..)| *p == path) {
                        Some((_, kind, body, delay)) => {
                            tokio::time::sleep(*delay).await;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                                 Connection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                        None => NOT_FOUND.to_owned(),
                    };
                    let _ = stream.write_all(response.as_bytes()).await;
                });
            }
        });
    }

    async fn server(routes: Vec<Route>) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        serve(listener, routes);
        port
    }

    fn html(path: &'static str, body: &str) -> Route {
        (path, "text/html", body.to_owned(), Duration::ZERO)
    }

    /// A block that fills the top of the page, so a capture can be checked
    /// by the color of one pixel.
    const BLOCK: &str = "<div style=\"height:120px;background:#123456\"></div>";

    async fn shoot(ctx: &ToolContext, input: Value) -> ToolOutput {
        let out = Screenshot.run(input, ctx).await;
        assert!(out.ok, "{}", out.content);
        out
    }

    /// The color at (x, y) of the screenshot `out` saved.
    fn pixel(ctx: &ToolContext, out: &ToolOutput, x: u32, y: u32) -> [u8; 3] {
        let path = ctx.roots.resolve(&out.images[0]).unwrap();
        image::open(path).unwrap().into_rgb8().get_pixel(x, y).0
    }

    #[tokio::test]
    async fn waits_for_modules_and_slow_data() {
        if no_browser() {
            return;
        }
        let script = |path, body: &str| {
            (
                path,
                "text/javascript",
                body.to_owned(),
                Duration::from_millis(200),
            )
        };
        let port = server(vec![
            html(
                "/",
                "<body style='margin:0'><div id=root></div>\
                 <script type=module src=/main.js></script>",
            ),
            script(
                "/main.js",
                "import { render } from '/render.js';\n\
                 render(await (await fetch('/data')).text());",
            ),
            script(
                "/render.js",
                "export const render = (html) => { root.innerHTML = html; };",
            ),
            (
                "/data",
                "text/plain",
                BLOCK.to_owned(),
                Duration::from_millis(1500),
            ),
        ])
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let target = format!("http://127.0.0.1:{port}/");
        let out = shoot(&ctx, json!({"target": target, "width": 400, "height": 300})).await;
        assert_eq!(out.summary, "400×300");
        assert_eq!(
            pixel(&ctx, &out, 200, 60),
            [0x12, 0x34, 0x56],
            "{}",
            out.content
        );
    }

    #[tokio::test]
    async fn waits_for_frames_and_animations() {
        if no_browser() {
            return;
        }
        let port = server(vec![html(
            "/",
            &format!(
                "<body style='margin:0'><script>\
                 requestAnimationFrame(() => {{\
                   document.body.innerHTML = '{BLOCK}';\
                   const fade = [{{opacity: 0}}, {{opacity: 1}}];\
                   document.body.firstChild.animate(fade, {{duration: 800}});\
                 }});</script>"
            ),
        )])
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let target = format!("http://127.0.0.1:{port}/");
        let out = shoot(&ctx, json!({"target": target, "width": 400, "height": 300})).await;
        assert_eq!(
            pixel(&ctx, &out, 200, 60),
            [0x12, 0x34, 0x56],
            "{}",
            out.content
        );
    }

    #[tokio::test]
    async fn dark_mode_reaches_css_and_scripts() {
        if no_browser() {
            return;
        }
        let page = "<style>body{margin:0;background:#fff}\
            @media (prefers-color-scheme: dark){body{background:#121212}}</style>\
            <div id=block style='height:120px'></div>\
            <script>const dark = matchMedia('(prefers-color-scheme: dark)').matches;\
            block.style.background = dark ? '#333333' : '#cccccc';</script>";
        let port = server(vec![html("/", page)]).await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let target = format!("http://127.0.0.1:{port}/");
        let dark = shoot(
            &ctx,
            json!({"target": target, "width": 400, "height": 300, "dark": true}),
        )
        .await;
        assert_eq!(pixel(&ctx, &dark, 200, 60), [0x33; 3]);
        assert_eq!(pixel(&ctx, &dark, 200, 250), [0x12; 3]);
        let light = shoot(&ctx, json!({"target": target, "width": 400, "height": 300})).await;
        assert_eq!(pixel(&ctx, &light, 200, 60), [0xcc; 3]);
        assert_eq!(pixel(&ctx, &light, 200, 250), [0xff; 3]);
    }

    #[tokio::test]
    async fn reports_console_errors() {
        if no_browser() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("page.html"),
            format!(
                "{BLOCK}<script>console.error('bad config', 42); undefinedThing.call();</script>"
            ),
        )
        .unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = shoot(
            &ctx,
            json!({"target": "page.html", "width": 400, "height": 300}),
        )
        .await;
        assert_eq!(out.summary, "400×300");
        let lines: Vec<&str> = out.content.lines().collect();
        assert!(
            lines[0].starts_with("Saved artifact:screenshots/page.png"),
            "{}",
            out.content
        );
        assert_eq!(
            lines[1..],
            [
                "Console errors (2):",
                "- bad config 42",
                "- ReferenceError: undefinedThing is not defined",
            ]
        );
    }

    #[tokio::test]
    async fn a_blank_page_comes_with_a_note() {
        if no_browser() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // The script is on a CDN, which a local page can't reach: nothing draws.
        std::fs::write(
            dir.path().join("app.html"),
            "<div id=root></div><script src='https://cdn.example.com/app.js'></script>\
             <script>App.mount(root)</script>",
        )
        .unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = shoot(
            &ctx,
            json!({"target": "app.html", "width": 400, "height": 300}),
        )
        .await;
        assert_eq!(out.summary, "400×300 · blank");
        assert!(out.image_for_model.is_some());
        let lines: Vec<&str> = out.content.lines().collect();
        assert!(
            lines[0].starts_with("The page rendered blank: nothing had drawn after")
                && lines[0].contains("(the image is all #ffffff)"),
            "{}",
            out.content
        );
        assert!(lines[1].starts_with("Saved artifact:screenshots/app.png"));
        assert_eq!(lines[2], "Failed requests (1):");
        assert!(
            lines[3].starts_with("- https://cdn.example.com/app.js (net::"),
            "{}",
            lines[3]
        );
        assert!(lines[4].starts_with("Local pages can't reach the internet"));
        assert_eq!(
            lines[5..],
            [
                "Console errors (1):",
                "- ReferenceError: App is not defined"
            ]
        );
    }

    #[tokio::test]
    async fn waits_for_a_dev_server_to_start_listening() {
        if no_browser() {
            return;
        }
        let port = {
            let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            probe.local_addr().unwrap().port()
        };
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
                .await
                .unwrap();
            serve(listener, vec![html("/", BLOCK)]);
        });
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let target = format!("localhost:{port}");
        let out = shoot(&ctx, json!({"target": target, "width": 400, "height": 300})).await;
        assert_ne!(pixel(&ctx, &out, 200, 60), [0xff; 3], "{}", out.content);
    }

    #[tokio::test]
    async fn a_dev_server_that_never_starts_is_named() {
        let port = {
            let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            probe.local_addr().unwrap().port()
        };
        let started = Instant::now();
        let error = wait_until_listening(&format!("http://localhost:{port}/"))
            .await
            .unwrap_err();
        assert!(started.elapsed() >= LISTEN_WAIT);
        assert_eq!(
            error,
            format!(
                "Nothing is listening on localhost:{port} yet. Start the dev server (or check its \
                 port), then take the screenshot again."
            )
        );
    }
}
