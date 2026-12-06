# Remote runners

A runner runs threads on another machine you control, such as a Mac Studio or a Linux box, while you follow them from your own window as if they were local. They keep going when your laptop sleeps or Muon quits.

This is experimental and self-hosted: you build and run `muon-runner` yourself.

![Settings → Runners with this Mac, two connected runners and one unreachable](shot:runners "Settings → Runners.")

## Set up the runner

On the machine that will run threads, with Rust installed and the Muon repository cloned:

```sh
cargo build --release -p muon-runner
R=target/release/muon-runner

# A token for your Mac. It's printed once.
$R pair-token --name Laptop

# The runner uses its own provider keys; your Mac never sends yours.
echo "$ANTHROPIC_API_KEY" | $R set-key anthropic

# Serve, with the built-in extensions. It listens on 127.0.0.1:7390.
$R serve --extensions src-tauri/resources/extensions
```

The runner keeps its own data, threads and settings in `~/.muon-runner`.

## Reach it from your Mac

The runner only listens on its own loopback address. Reach it through an SSH tunnel:

```sh
ssh -N -L 7390:127.0.0.1:7390 you@runner-host
```

or over Tailscale, after starting it with `--bind` on its Tailscale address. Muon accepts plain `http://` only to loopback and Tailscale addresses; anything else needs `https://` through a TLS proxy.

## Add it in Muon

1. Open **Settings → Runners** and click **Add runner…**.
2. Enter a name, the URL (`http://127.0.0.1:7390` through the tunnel), and the token from `pair-token`.
3. Click **Add**. Muon connects and checks the token before saving it, with your other keys.

New threads then show a **Runs on** picker: **This Mac** or a runner. A thread stays on the machine it started on. With more than one runner, **Run new threads on** in Settings sets the default.

## What's different on a runner

- Its threads, branches and processes live on the runner. The thread's branch is synced back to your repository, so you can review and merge as usual.
- Its keys, settings, extensions and MCP servers are its own. Change them with its files or its command line.
- Scheduled threads on a runner can only wait for threads on the same runner.

The full design, including what doesn't work remotely yet, is in [remote-runners.md](https://github.com/tobischw/muon/blob/main/docs/remote-runners.md). A runner can also host [shared projects](/docs/multiplayer) for several people.
