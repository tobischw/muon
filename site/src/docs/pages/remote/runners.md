# Remote runners

A runner is a computer of yours that stays on, such as a Mac Studio, a Linux box or a container, and runs `muon-runner`. Its agents keep going while your laptop sleeps or Muon is closed, and you follow them from your own window as if they were local.

A runner is a host like your Mac when it shares a project: the same invites, roles, presence and turns. It just never goes to sleep. Muon lists your Mac, your runners and computers other people share from together, in **Settings → Computers**.

## Set one up

On the server, download the install script, read it if you like, and run it:

```sh
curl -fsSL https://github.com/tobischw/muon/releases/latest/download/install-runner.sh -o install-runner.sh
sh install-runner.sh
```

It downloads `muon-runner` for macOS on Apple silicon, or Linux on x86-64 or ARM, checks it against the release's `SHA256SUMS`, and installs it to `~/.local/bin`. It doesn't need `sudo`. `--prefix DIR` installs somewhere else, and `--version v0.2.0` installs a particular release.

Then set it up:

```sh
muon-runner up
```

The first time, `up` asks:
- **A name** for the computer, which is what people see: `build-box`.
- **What kind of runner** it is. Each choice is a [profile](#profiles) that fills in the rest.
- **Where projects live**, `~/projects` by default. Every git repository in that folder becomes a project on the runner, and new ones show up within a minute, so `git clone` there is how you add one.
- **How it's reached.** When Tailscale is on, `up` offers to listen on its Tailscale address. Otherwise give it a [relay](/docs/multiplayer/relays), or press Enter to use an SSH tunnel.
- **Provider keys** the profile needs, such as an Anthropic key. They stay on the runner. You can also set them later with `muon-runner set-key anthropic`, or with the usual environment variables.

`up` remembers the answers in `~/.muon-runner/runner.json`. Later, `muon-runner up` starts it again without asking; `--reconfigure` asks again.

## Add it in Muon

Until one of your devices is added, `up` prints an invite link, and a QR code of it:

```text
build-box is up (Personal server).
Projects in /home/ana/projects: shop-app, site.

In Muon, open Add a runner, pick A server I control, and paste:

muon://join#eyJ2Ijox…
```

In Muon:

1. Open **Settings → Computers → Add a runner…**, or ⌘K and **Add a runner…**.
2. Pick **A server I control**. It shows the same two commands, with the profile you pick, so you can copy them from here.
3. Paste the link `up` printed, and click **Add**.
4. Muon shows a six-digit code, and so does the runner's terminal. If they match, answer `y` there.

The runner appears in the sidebar with its projects, and in **Settings → Computers** with its profile. Its threads keep running there; Muon follows them while it's open.

To add another of your devices later, run `muon-runner pair` on the runner for a new link.

## Profiles

A profile sets a runner's defaults in one pick. Muon ships three, in the **Runner profiles** extension:

| Profile | Turns use | Terminals |
|---|---|---|
| **Personal server** | The runner's keys | Only you |
| **Team server** | Each person's own keys; invites start from the Small team preset | Only you |
| **CI box** | The runner's keys, $20 a day per person | You and admins. Pick it only for a container or VM used for nothing else |

`muon-runner up --profile muon.runners/team` picks one without asking. A profile can also set relays, which provider keys `up` asks for, and the [sharing preset](/docs/multiplayer/sharing) for its invites. Any extension can add profiles with `contributes.runnerProfiles`; see the extension's README for the fields.

## Without a terminal: CI, Docker, services

`--yes` takes flags and what's remembered, and asks nothing:

```sh
muon-runner up --yes --name build-box --projects /srv/projects \
  --profile muon.runners/ci-box --relay wss://relay.example.org
```

With `--yes`, a device that waits to be let in is printed with its code; let it in with `muon-runner admit 482913`.

To start the runner at login and after a crash, print a user service and install it:

```sh
muon-runner service --print > ~/.config/systemd/user/muon-runner.service   # Linux
systemctl --user enable --now muon-runner
loginctl enable-linger "$USER"   # keep it running after you log out

muon-runner service --print > ~/Library/LaunchAgents/dev.muon.runner.plist   # macOS
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.muon.runner.plist
```

The repository has a `Dockerfile` for the runner: a small Debian image with `git`, running as a user that isn't root. No image is published yet, so build it yourself:

```sh
docker build -t muon-runner .
docker run -d --name muon-runner -p 127.0.0.1:7390:7390 \
  -v muon-data:/data -v "$PWD/projects:/projects" \
  -e ANTHROPIC_API_KEY muon-runner
docker logs muon-runner          # the invite link to paste into Muon
docker exec muon-runner muon-runner admit 482913
```

It runs `up --yes` with the CI box profile. Reach it through an SSH tunnel to the Docker host, or give it a relay with `--relay`.

## Sharing a runner's projects

A runner's projects are shared, but only with you until you invite someone. Invite people the way you would from your Mac: the project's menu, **Invite…**, then a preset or the fields. They join the same way, with the code to compare, and the runner's **Multiplayer** panel shows who's there and whose turn it is.

From the runner's terminal, `muon-runner invite --project <id> --label Ana` does the same, with the profile's preset when you don't give a role.

## Runners and teams

A team's server is a runner the team runs. When your organization's [team extension](/docs/multiplayer/teams) lists its servers, **Add a runner → My team's server** opens **Join a project**, which lists them: ask to join a server, or pick one of the projects it lists. Once you're let in, the server is one of your computers, in the same list as your own runners. There's no separate list of team servers to keep.

To run a team server, set it up with the **Team server** profile, and put the key `muon-runner host-key` prints in the team extension.

## Reaching it

`up` sets this up, but the options are the same as for [your Mac](/docs/multiplayer/pair#1-make-sure-they-can-reach-you):
- **Tailscale:** the runner listens on its Tailscale address, and invites name it.
- **A relay:** the runner stays connected to it, and invites name it first.
- **An SSH tunnel:** the runner listens on `127.0.0.1:7390`. Forward it with `ssh -N -L 7390:127.0.0.1:7390 you@runner-host`.

## Older runners

Runners set up before `up` paired with a token over HTTP. That still works, under **Add a runner → A server I control → Older runners**: run `muon-runner pair-token --name Laptop` on the runner and paste the URL and token. It's also, for now, the only way to run threads of a project that lives on your Mac on a runner: Muon sends the project's code there and syncs each thread's branch back. A runner added with a link works on its own projects; moving one of your Mac's projects there is next.

## What's different on a runner

- Its threads, branches and processes live on the runner.
- Its keys, settings, extensions and MCP servers are its own. Change them with its files or its command line.
- Scheduled threads on a runner can only wait for threads on the same runner.
- Recurring schedules of a runner's projects run on the runner, with your Mac closed. Their times stay in the time zone of whoever set them up.

The full design is in [remote-runners.md](https://github.com/tobischw/muon/blob/main/docs/remote-runners.md).
