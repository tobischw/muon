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

use super::{Access, CallView, ModelImage, Tool, ToolContext, ToolOutput, parse_input};
use crate::assets;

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
    /// A page on this machine: a dev server, a file or an artifact.
    Local(String),
    /// A page on the internet. Loading it sends a request out.
    Remote(String),
}

impl Target {
    fn parse(raw: &str) -> Self {
        let raw = raw.trim();
        let with_scheme = if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_owned()
        } else if is_local_host(raw) {
            format!("http://{raw}")
        } else {
            // A path: resolved against the worktree or artifacts later.
            return Self::Local(raw.to_owned());
        };
        let host = with_scheme.split("://").nth(1).unwrap_or_default();
        if is_local_host(host) {
            Self::Local(with_scheme)
        } else {
            Self::Remote(with_scheme)
        }
    }
}

fn is_local_host(rest: &str) -> bool {
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]") || host.ends_with(".localhost")
}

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
            Target::Local(_) => Access::Read,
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
        let url = match page_url(&input.target, ctx) {
            Ok(url) => url,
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

        if let Err(message) = capture(
            &browser,
            &url,
            &out,
            (width, height, scale),
            input.dark,
            ctx,
        )
        .await
        {
            return ToolOutput::error(message);
        }

        let shown = ctx.display(&out);
        let summary = format!("{width}×{height}");
        let mut output = ToolOutput::ok(format!("Saved {shown} ({summary}) of {url}"), summary)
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

/// The URL to load: web URLs as given, paths as `file://` URLs inside the roots.
fn page_url(raw: &str, ctx: &ToolContext) -> Result<String, ToolOutput> {
    match Target::parse(raw) {
        Target::Remote(url) => Ok(url),
        Target::Local(url) if url.contains("://") => Ok(url),
        Target::Local(path) => {
            let path = ctx.resolve(&path)?;
            if !path.is_file() {
                return Err(ToolOutput::error(format!("{raw} doesn't exist.")));
            }
            Ok(format!("file://{}", path.display()))
        }
    }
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

async fn capture(
    browser: &PathBuf,
    url: &str,
    out: &std::path::Path,
    (width, height, scale): (u32, u32, u32),
    dark: bool,
    ctx: &ToolContext,
) -> Result<(), String> {
    // A throwaway profile keeps runs independent of the user's browser.
    let profile =
        std::env::temp_dir().join(format!("muon-browser-{}", uuid::Uuid::new_v4().simple()));
    let mut command = Command::new(browser);
    command
        .args([
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--mute-audio",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--window-size={width},{height}"))
        .arg(format!("--force-device-scale-factor={scale}"))
        .arg(format!("--virtual-time-budget={SCRIPT_BUDGET_MS}"))
        .arg(format!("--screenshot={}", out.display()))
        .args(dark.then_some("--force-dark-mode"))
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
    fn local_targets_need_no_permission() {
        assert_eq!(
            Target::parse("localhost:5173/settings"),
            Target::Local("http://localhost:5173/settings".into())
        );
        assert_eq!(
            Target::parse("http://127.0.0.1:3000"),
            Target::Local("http://127.0.0.1:3000".into())
        );
        assert_eq!(
            Target::parse("dist/index.html"),
            Target::Local("dist/index.html".into())
        );
        assert_eq!(
            Target::parse("https://example.com"),
            Target::Remote("https://example.com".into())
        );
        assert_eq!(
            Target::parse("http://localhost.evil.com"),
            Target::Remote("http://localhost.evil.com".into())
        );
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
