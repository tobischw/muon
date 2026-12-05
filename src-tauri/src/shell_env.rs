//! Adopt the PATH of the user's login shell.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const MARKER: &str = "__MUON_PATH__";
/// A slow or hanging rc file must not hold up startup; the app then keeps its own PATH.
const TIMEOUT: Duration = Duration::from_secs(3);

pub fn adopt_login_path() {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    // Interactive login shell, so PATH set in .zshrc/.bashrc is included.
    // Markers separate PATH from anything the rc files print.
    let script = format!("printf '{MARKER}%s{MARKER}' \"$PATH\"");
    let mut command = Command::new(shell);
    command.args(["-ilc", &script]);
    let Some(stdout) = stdout_within(command, TIMEOUT) else {
        return;
    };
    if let Some(path) = stdout.split(MARKER).nth(1).filter(|p| !p.is_empty()) {
        // SAFETY: called once at startup before the app starts its threads. The
        // reader thread in `stdout_within` never touches the environment.
        unsafe { std::env::set_var("PATH", path) };
    }
}

/// The command's stdout, or `None` if it can't start or doesn't finish within `timeout`.
fn stdout_within(mut command: Command, timeout: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    // Read on a thread: a process the shell starts may hold the pipe open forever.
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    let output = receiver.recv_timeout(timeout).ok();
    let _ = child.kill();
    let _ = child.wait();
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_output_of_a_quick_command() {
        let mut command = Command::new("echo");
        command.arg("hi");
        assert_eq!(stdout_within(command, TIMEOUT).as_deref(), Some("hi\n"));
    }

    #[test]
    fn gives_up_on_a_hanging_shell() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        assert_eq!(stdout_within(command, Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
