# A small team

A few people sharing projects every day, without IT. Put the projects on a runner, a computer that stays on, so they're there when your laptop sleeps. Everyone needs a way to reach it: Tailscale, or a [relay](/docs/multiplayer/relays).

## 1. Set up the runner

On a Mac or Linux machine that stays on:

```sh
curl -fsSL https://github.com/tobischw/muon/releases/latest/download/install-runner.sh -o install-runner.sh
sh install-runner.sh
muon-runner up
```

When `up` asks what kind of runner it is, pick **Team server**. Each person's turns then use their own keys, and invites start from the Small team preset: up to 10 people, for a week. Projects are the git repositories in `~/projects`, so `git clone` there to add one. To start it at boot, see [Remote runners](/docs/remote/runners#without-a-terminal-ci-docker-services).

## 2. Add it to your Muon

`up` prints a `muon://join#…` link. In Muon, press ⌘K, choose **Add a runner…** → **A server I control**, paste the link and click **Add**. If the six-digit code matches the runner's, answer `y` there. You're the runner's owner, and its projects are in your sidebar.

## 3. Invite people

Right-click one of its projects → **Invite…**, enter a name, keep **Small team**, and click **Copy link**. Or on the runner, `muon-runner invite --project shop-app --label Ana`. They [join as usual](/docs/multiplayer/joining), and you let them in from the toast in Muon, or with `muon-runner admit <code>`.

## 4. Optional: a team list in Join

To let people pick projects in **Join a project…** without an invite to each:

1. Give the runner a `wss://` address behind a TLS proxy, as for [a relay](/docs/multiplayer/relays#option-a-behind-caddy), and save it with `muon-runner up --addr wss://muon.example.org/chamber`.
2. Make a team extension: a folder with a `muon-extension.json` like [the example](https://github.com/tobischw/muon/tree/main/docs/examples/team-extension), naming the server and the key `muon-runner host-key` prints:

   ```json
   "teams": [{ "id": "crew", "name": "Our team",
     "servers": [{ "name": "build-box", "url": "wss://muon.example.org/chamber", "hostKey": "<host-key>" }] }]
   ```

3. Everyone adds it with **Extensions → Install from folder…** and clicks **Ask to join** beside the server in Join. Let each person in with `muon-runner admit <code>`, or hand out one link: `muon-runner team-invite --label "Our team" --uses 10`.

## What you'll see

- The runner in everyone's sidebar, like `build-box`, with their projects.
- With a team list, its projects in **Join a project…**. Joining one waits for you and starts as Viewer; raise people in the **Multiplayer** panel.
- Agents keep working while your laptop sleeps.
