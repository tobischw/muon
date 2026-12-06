//! `muon-runner service --print`: a user service that runs `up --yes` at
//! login and after a crash, as a systemd unit on Linux or a launchd agent
//! on macOS. It's printed, not installed: where it goes is the owner's call.

use std::path::Path;

/// The launchd label, and the plist's file name.
const LABEL: &str = "dev.muon.runner";

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Systemd,
    Launchd,
}

impl Kind {
    pub fn for_this_os() -> Self {
        if cfg!(target_os = "macos") {
            Self::Launchd
        } else {
            Self::Systemd
        }
    }
}

/// The service file, and where to put it and how to start it.
pub fn print(kind: &Kind, exe: &Path, data: &Path) -> String {
    match kind {
        Kind::Systemd => systemd(exe, data),
        Kind::Launchd => launchd(exe, data),
    }
}

fn systemd(exe: &Path, data: &Path) -> String {
    format!(
        "# ~/.config/systemd/user/muon-runner.service
# Then: systemctl --user daemon-reload && systemctl --user enable --now muon-runner
#       loginctl enable-linger \"$USER\"   # keep it running after you log out
# Keys belong in {data}/config.json (`muon-runner set-key`), not in this file.
[Unit]
Description=Muon runner
After=network-online.target
Wants=network-online.target

[Service]
ExecStart={exe} up --yes --data {data}
Restart=on-failure
RestartSec=5
NoNewPrivileges=true

[Install]
WantedBy=default.target
",
        exe = exe.display(),
        data = data.display(),
    )
}

fn launchd(exe: &Path, data: &Path) -> String {
    let log = data.join("runner.log");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<!-- ~/Library/LaunchAgents/{LABEL}.plist
     Then: launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/{LABEL}.plist
     Keys belong in {data}/config.json (`muon-runner set-key`), not in this file. -->
<plist version=\"1.0\">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>up</string>
    <string>--yes</string>
    <string>--data</string>
    <string>{data}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
",
        exe = exe.display(),
        data = data.display(),
        log = log.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_kinds_run_up_yes_with_the_data_dir() {
        let exe = Path::new("/home/ana/.local/bin/muon-runner");
        let data = Path::new("/home/ana/.muon-runner");
        let unit = print(&Kind::Systemd, exe, data);
        assert!(unit.contains(
            "ExecStart=/home/ana/.local/bin/muon-runner up --yes --data /home/ana/.muon-runner"
        ));
        let plist = print(&Kind::Launchd, exe, data);
        assert!(plist.contains("<string>--yes</string>"));
        assert!(plist.contains("/home/ana/.muon-runner/runner.log"));
    }
}
