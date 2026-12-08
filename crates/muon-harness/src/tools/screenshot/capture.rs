//! Loading a page and capturing it once it has drawn: after its load event,
//! a quiet network, its web fonts, its finite animations and two frames.
//! A capture that comes out one flat color gets one more wait and a retry.

use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout_at;

use super::blank;
use super::browser::{Browser, Launch};
use super::cdp::{CdpError, Connection};
use super::watch::PageWatch;

/// The longest a page gets to load and settle before it's captured anyway.
pub(super) const SETTLE: Duration = Duration::from_secs(15);
/// After a blank capture: the least and the most to wait before retrying.
const BLANK_PAUSE: Duration = Duration::from_secs(2);
const BLANK_SETTLE: Duration = Duration::from_secs(5);
/// The least the settle script gets, even when the page used up `SETTLE`.
const SCRIPT_MIN: Duration = Duration::from_secs(1);

/// Waits, in the page, for web fonts, then for animations that end (capped,
/// so a slow one doesn't hold the capture), then for two frames so what
/// they changed is painted.
const SETTLE_SCRIPT: &str = "(async () => {
  await document.fonts.ready;
  const ending = document.getAnimations().filter(
    (a) => a.playState === 'running' && Number.isFinite(a.effect?.getComputedTiming().endTime),
  );
  await Promise.race([
    Promise.all(ending.map((a) => a.finished.catch(() => {}))),
    new Promise((done) => setTimeout(done, 3000)),
  ]);
  await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  return true;
})()";

/// What to capture and how.
pub(super) struct Page<'a> {
    pub url: &'a str,
    /// Keep the browser from reaching anything but this machine.
    pub loopback_only: bool,
    /// Width, height and device scale.
    pub size: (u32, u32, u32),
    pub dark: bool,
}

/// A capture and what happened on the way to it.
pub(super) struct Shot {
    pub png: Vec<u8>,
    /// The color the image is flat with, when nothing had drawn.
    pub blank: Option<[u8; 3]>,
    /// Requests still open when the settle time ran out, if it did.
    pub unsettled: Option<usize>,
    /// From navigation to the capture.
    pub waited: Duration,
    pub watch: PageWatch,
}

pub(super) async fn capture(program: &Path, page: &Page<'_>) -> Result<Shot, String> {
    let (width, height, _) = page.size;
    let mut browser = Browser::launch(&Launch {
        program,
        loopback_only: page.loopback_only,
        window: (width, height),
        dark: page.dark,
    })
    .map_err(|e| format!("Cannot start the browser: {e}"))?;
    let shot = drive(&mut browser.cdp, page).await;
    browser.close().await;
    shot
}

async fn drive<R, W>(cdp: &mut Connection<R, W>, page: &Page<'_>) -> Result<Shot, String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let failed = |e: CdpError| match e {
        CdpError::Closed => "The browser quit before taking the screenshot.".to_owned(),
        e => format!("The browser failed: {e}."),
    };
    open_page(cdp, page).await.map_err(failed)?;

    let started = Instant::now();
    let mut watch = PageWatch::new(started);
    let navigation = cdp
        .call("Page.navigate", json!({"url": page.url}))
        .await
        .map_err(failed)?;
    if let Some(error) = navigation["errorText"].as_str().filter(|e| !e.is_empty()) {
        return Err(format!("Couldn't load {} ({error}).", page.url));
    }
    watch.navigating(
        navigation["frameId"].as_str(),
        navigation["loaderId"].as_str(),
    );

    let mut settled = settle(cdp, &mut watch, started + SETTLE)
        .await
        .map_err(failed)?;
    let mut png = screenshot(cdp).await.map_err(failed)?;
    let mut blank = blank::flat_color(&png);
    if blank.is_some() {
        // Give it longer: a dev server still compiling, a slow API.
        let retry_at = Instant::now() + BLANK_PAUSE;
        wait_until(cdp, &mut watch, retry_at)
            .await
            .map_err(failed)?;
        settled = settle(cdp, &mut watch, retry_at + BLANK_SETTLE)
            .await
            .map_err(failed)?;
        png = screenshot(cdp).await.map_err(failed)?;
        blank = blank::flat_color(&png);
    }
    for event in cdp.take_events() {
        watch.observe(&event, Instant::now());
    }
    Ok(Shot {
        png,
        blank,
        unsettled: (!settled).then(|| watch.open_requests()),
        waited: started.elapsed(),
        watch,
    })
}

/// A fresh tab, attached, sized and in the right color scheme.
async fn open_page<R, W>(cdp: &mut Connection<R, W>, page: &Page<'_>) -> Result<(), CdpError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let target = cdp
        .call("Target.createTarget", json!({"url": "about:blank"}))
        .await?;
    let session = cdp
        .call(
            "Target.attachToTarget",
            json!({"targetId": target["targetId"], "flatten": true}),
        )
        .await?;
    cdp.use_session(session["sessionId"].as_str().unwrap_or_default().to_owned());
    for domain in ["Page.enable", "Network.enable", "Runtime.enable"] {
        cdp.call(domain, json!({})).await?;
    }
    let (width, height, scale) = page.size;
    cdp.call(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": width, "height": height, "deviceScaleFactor": scale, "mobile": false}),
    )
    .await?;
    let scheme = if page.dark { "dark" } else { "light" };
    cdp.call(
        "Emulation.setEmulatedMedia",
        json!({"features": [{"name": "prefers-color-scheme", "value": scheme}]}),
    )
    .await?;
    Ok(())
}

/// Wait for the page to load and its network to go quiet, then for the
/// settle script. False if `deadline` came first.
async fn settle<R, W>(
    cdp: &mut Connection<R, W>,
    watch: &mut PageWatch,
    deadline: Instant,
) -> Result<bool, CdpError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    loop {
        if watch.crashed {
            return Err(CdpError::Command {
                method: "Loading the page".into(),
                message: "the page crashed".into(),
            });
        }
        let now = Instant::now();
        if watch.settled(now) {
            break;
        }
        if now >= deadline {
            return Ok(false);
        }
        let wake = watch.settles_at().map_or(deadline, |at| at.min(deadline));
        if let Ok(event) = timeout_at(wake.into(), cdp.next_event()).await {
            watch.observe(&event?, Instant::now());
        }
    }
    let script_deadline = deadline.max(Instant::now() + SCRIPT_MIN);
    let evaluate = cdp.call(
        "Runtime.evaluate",
        json!({"expression": SETTLE_SCRIPT, "awaitPromise": true, "returnByValue": true}),
    );
    // A page that navigated away or never resolves still gets captured.
    match timeout_at(script_deadline.into(), evaluate).await {
        Ok(Err(CdpError::Closed)) => Err(CdpError::Closed),
        _ => Ok(true),
    }
}

/// Keep watching the page until `until`.
async fn wait_until<R, W>(
    cdp: &mut Connection<R, W>,
    watch: &mut PageWatch,
    until: Instant,
) -> Result<(), CdpError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    while let Ok(event) = timeout_at(until.into(), cdp.next_event()).await {
        watch.observe(&event?, Instant::now());
    }
    Ok(())
}

async fn screenshot<R, W>(cdp: &mut Connection<R, W>) -> Result<Vec<u8>, CdpError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let shot = cdp
        .call("Page.captureScreenshot", json!({"format": "png"}))
        .await?;
    let data = shot["data"].as_str().unwrap_or_default();
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| CdpError::Command {
            method: "Page.captureScreenshot".into(),
            message: format!("the image wasn't base64: {e}"),
        })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, Rgb, RgbImage};
    use serde_json::Value;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

    use super::*;

    fn png_base64(color: [u8; 3]) -> String {
        let mut image = RgbImage::from_pixel(200, 200, Rgb([255, 255, 255]));
        for x in 0..200 {
            for y in 0..40 {
                image.put_pixel(x, y, Rgb(color));
            }
        }
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn request(id: &str, kind: &str, url: &str) -> Value {
        json!({"method": "Network.requestWillBeSent",
               "params": {"requestId": id, "type": kind, "request": {"url": url}}})
    }

    /// A browser that answers calls and, on navigation, loads a page that
    /// fetches for a while and logs an error.
    async fn fake_browser(
        mut input: DuplexStream,
        mut output: DuplexStream,
        header: [u8; 3],
    ) -> Vec<String> {
        let mut methods = Vec::new();
        let send = |value: Value| {
            let mut bytes = serde_json::to_vec(&value).unwrap();
            bytes.push(0);
            bytes
        };
        loop {
            let mut bytes = Vec::new();
            loop {
                match input.read_u8().await {
                    Ok(0) => break,
                    Ok(byte) => bytes.push(byte),
                    Err(_) => return methods,
                }
            }
            let call: Value = serde_json::from_slice(&bytes).unwrap();
            let method = call["method"].as_str().unwrap().to_owned();
            methods.push(method.clone());
            let result = match method.as_str() {
                "Target.createTarget" => json!({"targetId": "t"}),
                "Target.attachToTarget" => json!({"sessionId": "s"}),
                "Page.navigate" => {
                    for event in [
                        request("doc", "Document", "http://127.0.0.1:1/"),
                        json!({"method": "Network.responseReceived",
                               "params": {"requestId": "doc", "response": {"status": 404}}}),
                        json!({"method": "Network.loadingFinished", "params": {"requestId": "doc"}}),
                        request("api", "Fetch", "http://127.0.0.1:1/api"),
                    ] {
                        output.write_all(&send(event)).await.unwrap();
                    }
                    json!({"frameId": "main", "loaderId": "doc"})
                }
                "Runtime.evaluate" => json!({"result": {"type": "boolean", "value": true}}),
                "Page.captureScreenshot" => json!({"data": png_base64(header)}),
                _ => json!({}),
            };
            output
                .write_all(&send(json!({"id": call["id"], "result": result})))
                .await
                .unwrap();
            if method == "Page.navigate" {
                tokio::time::sleep(Duration::from_millis(300)).await;
                for event in [
                    json!({"method": "Page.loadEventFired", "params": {}}),
                    json!({"method": "Runtime.exceptionThrown", "params": {"exceptionDetails":
                        {"exception": {"description": "TypeError: x is undefined"}}}}),
                    json!({"method": "Network.loadingFinished", "params": {"requestId": "api"}}),
                ] {
                    output.write_all(&send(event)).await.unwrap();
                }
            }
        }
    }

    #[tokio::test]
    async fn waits_for_load_and_a_quiet_network_then_captures() {
        let (client_out, browser_in) = duplex(1 << 20);
        let (browser_out, client_in) = duplex(1 << 20);
        let browser = tokio::spawn(fake_browser(browser_in, browser_out, [17, 34, 51]));
        let mut cdp = Connection::new(client_in, client_out);
        let page = Page {
            url: "http://127.0.0.1:1/",
            loopback_only: true,
            size: (200, 200, 1),
            dark: true,
        };
        let shot = drive(&mut cdp, &page).await.unwrap();
        drop(cdp);
        let methods = browser.await.unwrap();
        assert_eq!(
            methods,
            [
                "Target.createTarget",
                "Target.attachToTarget",
                "Page.enable",
                "Network.enable",
                "Runtime.enable",
                "Emulation.setDeviceMetricsOverride",
                "Emulation.setEmulatedMedia",
                "Page.navigate",
                "Runtime.evaluate",
                "Page.captureScreenshot",
            ]
        );
        assert_eq!(shot.blank, None);
        assert_eq!(shot.unsettled, None);
        assert!(shot.waited >= Duration::from_millis(300) + super::super::watch::QUIET);
        assert_eq!(shot.watch.status, Some(404));
        assert_eq!(
            shot.watch.problems(3, true),
            ["Console errors (1):", "- TypeError: x is undefined"]
        );
    }

    #[tokio::test]
    async fn a_blank_capture_is_retried_once() {
        let (client_out, browser_in) = duplex(1 << 20);
        let (browser_out, client_in) = duplex(1 << 20);
        let browser = tokio::spawn(fake_browser(browser_in, browser_out, [255, 255, 255]));
        let mut cdp = Connection::new(client_in, client_out);
        let page = Page {
            url: "http://127.0.0.1:1/",
            loopback_only: true,
            size: (200, 200, 1),
            dark: false,
        };
        let shot = drive(&mut cdp, &page).await.unwrap();
        drop(cdp);
        let methods = browser.await.unwrap();
        let captures = methods
            .iter()
            .filter(|m| *m == "Page.captureScreenshot")
            .count();
        assert_eq!(captures, 2);
        assert_eq!(shot.blank, Some([255, 255, 255]));
        assert!(shot.waited >= BLANK_PAUSE);
    }
}
