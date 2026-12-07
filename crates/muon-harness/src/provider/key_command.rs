//! Keys a command prints (`auth.command`, the same idea as Claude Code's
//! `apiKeyHelper`): for keys that expire, or live in a password manager, a
//! vault or behind a company sign-in. The command's output is the provider's
//! key. It's kept in memory only, for a while, and the command runs again
//! when the provider refuses the key.
//!
//! Core decides where a command may come from (the user's settings and the
//! organization's managed settings, nothing else). Here it runs in `/bin/sh`
//! without startup files, from the home folder, with Muon's PATH (adopted from
//! the login shell at launch) minus relative entries, without provider keys
//! in its environment, and with `MUON_PROVIDER` set to the provider's id.
//! Neither its output nor its errors are ever logged or shown: a failure
//! names the command and how it ended.

use std::fmt;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;

use crate::protocol::KeyCommandInfo;
use crate::{child_env, processes};

/// How long a command may take. Long enough for a password manager to ask
/// for a fingerprint, short enough that a hung command doesn't stall a turn.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Tells the command which provider wants a key, so one script can serve several.
pub const PROVIDER_VAR: &str = "MUON_PROVIDER";
/// The longest key accepted, as for Claude Code's helper.
const MAX_KEY_BYTES: usize = 16 * 1024;
/// How long to keep reading after the command exits, for output still in
/// flight from something it left running.
const PIPE_GRACE: Duration = Duration::from_secs(1);
/// How much of a long command a message shows.
const SHOWN_CHARS: usize = 80;

/// One provider's key command, with the last key it printed.
pub struct KeyCommand {
    info: KeyCommandInfo,
    /// How long a key is used before the command runs again; zero runs it
    /// for every request.
    ttl: Duration,
    /// Held while the command runs, so it runs once at a time and requests
    /// that come meanwhile wait for its result.
    last: Mutex<Option<Run>>,
}

struct Run {
    result: Result<String, String>,
    finished: Instant,
}

/// Names the command, never a key.
impl fmt::Debug for KeyCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyCommand")
            .field("info", &self.info)
            .field("ttl", &self.ttl)
            .finish_non_exhaustive()
    }
}

impl KeyCommand {
    pub fn new(info: KeyCommandInfo, ttl: Duration) -> Self {
        Self {
            info,
            ttl,
            last: Mutex::new(None),
        }
    }

    pub fn info(&self) -> &KeyCommandInfo {
        &self.info
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// The key for `provider`: the last one while it's younger than the TTL,
    /// else what the command prints now. A request that asks while the
    /// command runs gets that run's result, failures included.
    pub(super) async fn key(&self, provider: &str) -> Result<String, String> {
        let asked = Instant::now();
        let mut last = self.last.lock().await;
        if let Some(run) = last.as_ref() {
            let ran_meanwhile = run.finished >= asked;
            let fresh = run.result.is_ok() && run.finished.elapsed() < self.ttl;
            if ran_meanwhile || fresh {
                return run.result.clone();
            }
        }
        self.run_into(&mut last, provider).await
    }

    /// A new key after the provider refused `rejected` at `refused_at`: what
    /// another request's renewal got since then, else a new run.
    pub(super) async fn renew(
        &self,
        provider: &str,
        rejected: &str,
        refused_at: Instant,
    ) -> Result<String, String> {
        let mut last = self.last.lock().await;
        if let Some(run) = last.as_ref() {
            let renewed = run.finished >= refused_at;
            let other_key = run.result.as_deref().is_ok_and(|key| key != rejected);
            if renewed || other_key {
                return run.result.clone();
            }
        }
        self.run_into(&mut last, provider).await
    }

    async fn run_into(&self, last: &mut Option<Run>, provider: &str) -> Result<String, String> {
        let result = run(&self.info.command, provider, TIMEOUT).await;
        *last = Some(Run {
            result: result.clone(),
            finished: Instant::now(),
        });
        result
    }
}

/// Run `command` for `provider` and check that it printed a key. Errors name
/// the command and how it ended, never what it printed.
pub async fn run(command: &str, provider: &str, timeout: Duration) -> Result<String, String> {
    let shown = shown(command);
    let mut shell = tokio::process::Command::new("/bin/sh");
    child_env::scrub(shell.as_std_mut());
    let home = dirs::home_dir().unwrap_or_else(|| "/".into());
    let mut child = shell
        .arg("-c")
        .arg(command)
        // sh reads the files these name even with -c.
        .env_remove("BASH_ENV")
        .env_remove("ENV")
        .env("PATH", child_env::absolute_path())
        .env(PROVIDER_VAR, provider)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // Never read: scripts that trace (`set -x`) print the key there.
        .stderr(Stdio::null())
        // Its own group, so a timeout stops everything it started.
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't run {shown}: {e}"))?;
    let mut group = StopOnDrop(child.id());
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut output = tokio::spawn(async move { read_capped(&mut stdout).await });

    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => return Err(format!("Couldn't run {shown}: {e}")),
        Err(_) => {
            return Err(format!(
                "{shown} didn't finish within {} s",
                timeout.as_secs()
            ));
        }
    };
    let printed = match tokio::time::timeout(PIPE_GRACE, &mut output).await {
        Ok(printed) => printed,
        // Something it started in the background still holds its output.
        Err(_) => {
            processes::signal_group(group.0, libc::SIGKILL);
            output.await
        }
    };
    group.0 = None;
    if !status.success() {
        return Err(format!(
            "{shown} {}. Run it in a terminal to see why.",
            ended(status)
        ));
    }
    let printed = printed.map_err(|e| format!("Couldn't read what {shown} printed: {e}"))?;
    checked_key(printed).map_err(|why| format!("{shown} {why}"))
}

/// Stops the command's whole group when dropped while armed: on a timeout,
/// or when the request waiting for the key goes away (a stopped turn).
struct StopOnDrop(Option<u32>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        processes::signal_group(self.0.take(), libc::SIGKILL);
    }
}

/// Everything the pipe delivers until it closes, keeping one byte more than
/// a key may have so a longer output is noticed.
async fn read_capped(pipe: &mut (impl AsyncReadExt + Unpin)) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n @ 1..) = pipe.read(&mut chunk).await {
        let room = (MAX_KEY_BYTES + 1).saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
    kept
}

/// The key in what a command printed: one token of visible ASCII, without
/// the whitespace around it. Says what's wrong without repeating it.
fn checked_key(printed: Vec<u8>) -> Result<String, &'static str> {
    let text = String::from_utf8(printed).map_err(|_| "printed something that isn't text")?;
    let key = text.trim();
    if key.is_empty() {
        return Err("printed nothing. It must print the key.");
    }
    if key.len() > MAX_KEY_BYTES || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err("printed more than a key. It must print only the key, on one line.");
    }
    Ok(key.to_owned())
}

fn ended(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("failed with exit code {code}"),
        None => "was stopped by a signal".into(),
    }
}

/// The command in backticks, shortened when long.
fn shown(command: &str) -> String {
    let command = command.trim();
    if command.chars().count() <= SHOWN_CHARS {
        return format!("`{command}`");
    }
    let start: String = command.chars().take(SHOWN_CHARS).collect();
    format!("`{start}…`")
}

/// Enough of a key to tell keys apart, never enough to use: `sk-…abcd`, or
/// only its length when it's short.
pub fn masked(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 16 {
        return format!("{} characters", chars.len());
    }
    let start: String = chars[..3].iter().collect();
    let end: String = chars[chars.len() - 4..].iter().collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::*;

    fn info(command: &str) -> KeyCommandInfo {
        KeyCommandInfo {
            command: command.into(),
            setting: "auth.commands".into(),
            by_organization: false,
            locked: false,
        }
    }

    /// A command that counts its runs in `dir`'s `runs` file and prints `key-<run>`.
    fn counting(dir: &Path) -> String {
        let runs = dir.join("runs");
        format!(
            "echo run >> '{0}'; printf 'key-%s' \"$(wc -l < '{0}' | tr -d ' ')\"",
            runs.display()
        )
    }

    fn runs(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("runs"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[tokio::test]
    async fn the_output_is_trimmed_and_the_provider_named() {
        let key = run("printf '  sk-%s\\n' \"$MUON_PROVIDER\"", "openai", TIMEOUT).await;
        assert_eq!(key.unwrap(), "sk-openai");
    }

    #[tokio::test]
    async fn provider_keys_stay_out_of_its_environment() {
        child_env::note_key_vars(["MUON_KEY_COMMAND_TEST_KEY".to_owned()]);
        // SAFETY: only this test reads or writes this variable.
        unsafe { std::env::set_var("MUON_KEY_COMMAND_TEST_KEY", "secret") };
        let key = run(
            "printf 'k-%s' \"${MUON_KEY_COMMAND_TEST_KEY:-none}\"",
            "x",
            TIMEOUT,
        )
        .await;
        assert_eq!(key.unwrap(), "k-none");
    }

    /// The commands print `SECRET…` words their own text doesn't hold, so a
    /// message that has one leaked the output.
    fn leaks(error: &str) -> bool {
        ["SECRETOUT", "SECRETERR", "SECRETKEY", "Hello"]
            .iter()
            .any(|word| error.contains(word))
    }

    #[tokio::test]
    async fn failures_name_the_command_but_never_what_it_printed() {
        let cases = [
            (
                "printf 'SECRET%s' OUT; printf 'SECRET%s' ERR >&2; exit 3",
                "failed with exit code 3",
            ),
            ("printf ''", "printed nothing"),
            (
                "printf 'Hel%s\\n' lo; printf 'SECRET%s' KEY",
                "printed more than a key",
            ),
            ("printf 'SECRET%s other' KEY", "printed more than a key"),
            ("kill -9 $$", "stopped by a signal"),
        ];
        for (command, why) in cases {
            let error = run(command, "x", TIMEOUT).await.unwrap_err();
            assert!(error.contains(why), "{command}: {error}");
            assert!(error.contains(&format!("`{command}`")), "{error}");
            assert!(!leaks(&error), "{error}");
        }
    }

    #[tokio::test]
    async fn a_command_that_hangs_is_stopped() {
        let started = Instant::now();
        let command = "printf 'SECRET%s' KEY; sleep 30";
        let error = run(command, "x", Duration::from_millis(300))
            .await
            .unwrap_err();
        assert!(error.contains("didn't finish within"), "{error}");
        assert!(!leaks(&error), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_background_process_holding_its_output_doesnt_hold_the_key() {
        let started = Instant::now();
        let key = run("(sleep 30 &); echo sk-done", "x", TIMEOUT).await;
        assert_eq!(key.unwrap(), "sk-done");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn keys_are_kept_for_the_ttl() {
        let dir = tempfile::tempdir().unwrap();
        let kept = KeyCommand::new(info(&counting(dir.path())), Duration::from_secs(300));
        assert_eq!(kept.key("p").await.unwrap(), "key-1");
        assert_eq!(kept.key("p").await.unwrap(), "key-1");
        assert_eq!(runs(dir.path()), 1);

        let every_time = KeyCommand::new(info(&counting(dir.path())), Duration::ZERO);
        assert_eq!(every_time.key("p").await.unwrap(), "key-2");
        assert_eq!(every_time.key("p").await.unwrap(), "key-3");
    }

    #[tokio::test]
    async fn failures_are_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let flag = dir.path().join("ok");
        let command = format!("test -e '{}' && echo sk-now-ok", flag.display());
        let helper = KeyCommand::new(info(&command), Duration::from_secs(300));
        assert!(helper.key("p").await.is_err());
        std::fs::write(&flag, "").unwrap();
        assert_eq!(helper.key("p").await.unwrap(), "sk-now-ok");
    }

    #[tokio::test]
    async fn requests_at_the_same_time_share_one_run() {
        let dir = tempfile::tempdir().unwrap();
        let command = format!("sleep 0.3; {}", counting(dir.path()));
        for ttl in [Duration::from_secs(300), Duration::ZERO] {
            let helper = Arc::new(KeyCommand::new(info(&command), ttl));
            let before = runs(dir.path());
            let asks = (0..6).map(|_| {
                let helper = helper.clone();
                tokio::spawn(async move { helper.key("p").await })
            });
            let keys: Vec<String> = futures::future::join_all(asks)
                .await
                .into_iter()
                .map(|joined| joined.unwrap().unwrap())
                .collect();
            assert_eq!(runs(dir.path()), before + 1, "{ttl:?}");
            assert!(keys.iter().all(|k| *k == keys[0]), "{keys:?}");
        }
    }

    #[tokio::test]
    async fn a_refused_key_is_renewed_once_for_everyone_who_had_it() {
        let dir = tempfile::tempdir().unwrap();
        let helper = KeyCommand::new(info(&counting(dir.path())), Duration::from_secs(300));
        let old = helper.key("p").await.unwrap();
        let refused_at = Instant::now();
        let first = helper.renew("p", &old, refused_at).await.unwrap();
        let second = helper.renew("p", &old, refused_at).await.unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("key-2", "key-2"));
        assert_eq!(helper.key("p").await.unwrap(), "key-2", "kept");
        assert_eq!(runs(dir.path()), 2);
    }

    #[test]
    fn masked_keys_keep_only_their_ends() {
        assert_eq!(masked("sk-ant-api03-abcdefghijklmnop-wxyz"), "sk-…wxyz");
        assert_eq!(masked("short-key"), "9 characters");
    }

    #[tokio::test]
    async fn debug_never_shows_keys() {
        let helper = KeyCommand::new(info("printf 'sk-%s' secret-value"), TIMEOUT);
        assert_eq!(helper.key("p").await.unwrap(), "sk-secret-value");
        let shown = format!("{helper:?}");
        assert!(
            shown.contains("printf") && !shown.contains("sk-secret-value"),
            "{shown}"
        );
    }
}
