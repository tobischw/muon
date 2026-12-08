//! A headless Chromium driven over `--remote-debugging-pipe`: the browser
//! reads DevTools calls on its fd 3 and writes replies and events to fd 4.
//! A pipe rather than a debugging port means no other program on the
//! machine can connect to the browser while it runs.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::json;
use tokio::net::unix::pipe;
use tokio::process::{Child, Command};

use super::cdp::Connection;

/// Chrome resolves no host name but these, and connects to no address but
/// these (it applies the rules to IP literals too), so a local page's
/// scripts can't send what they read anywhere else. Images, `fetch` and
/// WebSockets to other addresses all fail (see the tests).
const LOOPBACK_ONLY: &str = "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, \
     EXCLUDE *.localhost, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE 0.0.0.0";

/// How long a closing browser gets before it's killed.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

pub(super) struct Launch<'a> {
    pub program: &'a Path,
    /// Keep the browser from reaching anything but this machine.
    pub loopback_only: bool,
    /// The window's width and height in CSS pixels.
    pub window: (u32, u32),
    pub dark: bool,
}

pub(super) struct Browser {
    child: Child,
    /// A throwaway profile, so runs are independent of the user's browser.
    profile: PathBuf,
    pub cdp: Connection<pipe::Receiver, pipe::Sender>,
}

impl Browser {
    pub fn launch(launch: &Launch) -> io::Result<Self> {
        let profile =
            std::env::temp_dir().join(format!("muon-browser-{}", uuid::Uuid::new_v4().simple()));
        let (calls_in, calls_out) = io::pipe()?;
        let (replies_in, replies_out) = io::pipe()?;
        let (width, height) = launch.window;

        let mut command = Command::new(launch.program);
        crate::child_env::scrub(command.as_std_mut());
        command
            .args([
                "--headless=new",
                "--remote-debugging-pipe",
                "--disable-gpu",
                "--hide-scrollbars",
                "--no-first-run",
                "--no-default-browser-check",
                "--mute-audio",
                "--disable-extensions",
                "--disable-background-networking",
            ])
            .args(launch.loopback_only.then_some(LOOPBACK_ONLY))
            // WebRTC can reach out over UDP without the resolver; this turns it off.
            .args(
                launch
                    .loopback_only
                    .then_some("--force-webrtc-ip-handling-policy=disable_non_proxied_udp"),
            )
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--window-size={width},{height}"))
            // The page's dark mode is emulated over DevTools; this darkens
            // the browser's own parts (form controls, scrollbars) to match.
            .args(launch.dark.then_some("--force-dark-mode"))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            // Chromium logs freely; an unread pipe would fill and stall it.
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let (read_fd, write_fd) = (calls_in.as_raw_fd(), replies_out.as_raw_fd());
        // SAFETY: the closure makes only async-signal-safe calls (fcntl, dup2)
        // between fork and exec. It copies both ends above fd 9 first, so
        // placing one can't overwrite the other; the copies close on exec,
        // and the dup2 targets don't.
        unsafe {
            command.pre_exec(move || {
                let read = libc::fcntl(read_fd, libc::F_DUPFD_CLOEXEC, 10);
                let write = libc::fcntl(write_fd, libc::F_DUPFD_CLOEXEC, 10);
                if read == -1
                    || write == -1
                    || libc::dup2(read, 3) == -1
                    || libc::dup2(write, 4) == -1
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        // Only the browser holds its ends now, so ours see the end of the
        // stream when it exits.
        drop((calls_in, replies_out));
        let writer = pipe::Sender::from_owned_fd(OwnedFd::from(calls_out))?;
        let reader = pipe::Receiver::from_owned_fd(OwnedFd::from(replies_in))?;
        Ok(Self {
            child,
            profile,
            cdp: Connection::new(reader, writer),
        })
    }

    /// Ask the browser to quit, and kill it if it doesn't.
    pub async fn close(mut self) {
        let _ = tokio::time::timeout(CLOSE_GRACE, self.cdp.call("Browser.close", json!({}))).await;
        if tokio::time::timeout(CLOSE_GRACE, self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Kills the browser if `close` didn't run (a timeout, a cancel).
        let _ = self.child.start_kill();
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}
