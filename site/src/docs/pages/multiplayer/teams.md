# Teams and organizations

An organization can set Muon up once for everyone: its relays and servers, how its people usually share, and the settings IT wants to control. Two things do this: a **team extension** that people install, and a **managed settings** file IT puts on each Mac.

## What a team extension adds

- **Relays.** A Mac that shares a project registers with the team's relays, and its invites name them, besides any relays in **Settings → Multiplayer**. People on other networks can join without setting anything up.
- **Servers.** Computers the organization runs `muon-runner` on, like a build server, each with the key it must present. **Join a project…** lists them. Muon checks the key on every connection, so a wrong server fails instead of being trusted.
- **Presets.** The team's ways to share are listed first in the [Share dialog](/docs/multiplayer/sharing#presets).
- **Defaults** for newly shared projects: whose keys pay, what waits for approval, and the daily budget. What you pick in the dialog wins, then the team's value, then **Settings → Multiplayer**. With several teams installed, each default comes from the first team that sets it.

When you install one, the consent dialog says plainly what it does, like "Adds Acme's relay and servers, and sets defaults for sharing". If an update changes a relay, a server or its key, the presets or the defaults, it asks again.

## Making a team extension

An extension with `teams` in its `contributes`. A complete example is in [docs/examples/team-extension](https://github.com/tobischw/muon/tree/main/docs/examples/team-extension):

```json
"sharingPresets": [{
  "id": "acme-default", "title": "Acme colleagues",
  "description": "Colleagues for 30 days, on their own keys. Commands wait for you.",
  "role": "collaborator", "turns": "members", "inviteExpires": "30d", "uses": 20, "floor": "autoEdit"
}],
"teams": [{
  "id": "acme", "name": "Acme",
  "relays": ["wss://relay.acme.dev"],
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<the server's host key>" }],
  "presets": ["acme-default"],
  "policy": { "turns": "members", "floor": "autoEdit", "dailyBudget": 10 }
}]
```

1. **Pick an id** under your publisher, like `acme.team`.
2. **Run a relay** if people share from home networks, and put its `wss://` address in `relays`. See [Running a relay](/docs/multiplayer/relays).
3. **Add your servers.** On each one, print its key and put it in `hostKey`, with the address people connect to in `url`:

   ```sh
   muon-runner host-key    # prints the key, and its fingerprint to compare
   ```

4. **Add presets** for how your teams share, and list their ids in `presets`. They take the fields of the Share dialog:

   | Field | Values |
   |---|---|
   | `role` | `viewer`, `commenter`, `collaborator`, `approver` or `admin` |
   | `inviteExpires` | `1h`, `1d`, `7d` or `30d` |
   | `uses` | 1 to 100 (default 1) |
   | `turns` | `members` (each person's own keys) or `host` (the sharing Mac's) |
   | `floor` | `autoEdit` (commands wait for approval) or `ask` (edits and commands do) |
   | `dailyBudget` | US dollars a day per person, only with `"turns": "host"` |

5. **Set the `policy`** new shares start with: `turns`, `floor` and `dailyBudget`, each optional.

A preset or policy can't hold more than the dialog offers by hand: no Owner role, no Auto-allow floor, no other expiries, and no budget on members' own keys. Relays and server addresses must be `wss://`. An extension that breaks these rules doesn't load.

Then hand it out in one of three ways:

- **A marketplace.** Publish it to your organization's marketplace, and people install it from **Extensions**.
- **A file.** Pack it into a `.tgz` (see [Building an extension](/docs/extensions/building)), and people use **Extensions → Install from file…** to add it.
- **Managed settings**, below, which install it on every Mac at launch.

## Your team's servers in Join

With a team extension installed, **Join a project…** lists each of the team's servers under the field:

- **Projects it lists for you,** each with **Join**. Joining waits for an admin of the project to let you in, after comparing a code, as with an invite.
- **"Ask to join to see its projects."** until this Mac is a member of the server. **Ask to join** waits for whoever runs the server to let you in; then the list shows its projects.

A server lists only the projects shared with `--listed`, and only to its members: a stranger sees nothing, and members see a project's name and description, never what's in it. On the server:

```sh
muon-runner serve --share shop-app --listed    # list shop-app for the server's members
muon-runner team-invite --label Acme --uses 20 --expires 7d   # makes people members of the server
muon-runner members                            # who's waiting, with their codes
muon-runner admit 482913
```

A team invite opens like any other invite link, and lasts a day unless you pass `--expires`. Once let in, people pick projects from the server's list. A server set up with `muon-runner up --profile muon.runners/team` lists every project in its projects folder this way. More on runners in [Remote runners](/docs/remote/runners).

A project shared from your Mac can be listed too, with **Listed for the team** in its Share dialog and an optional one-line description. Join lists only the servers a team extension names, though, so people see it there only if your team lists this Mac.

## Managed settings

For IT: an optional file that sets settings, locks some of them, and installs extensions.

| | |
|---|---|
| Where | `/Library/Application Support/Muon/managed.json` (`/etc/muon/managed.json` on Linux) |
| Who may write it | Only root. Muon ignores the file unless root owns it and nobody else can write it, and Settings says why. |
| When it's read | Once, at launch. Changes apply the next time Muon starts. |

```json
{
  "settings": { "multiplayer.enabled": true, "multiplayer.relays": ["wss://relay.acme.dev"] },
  "lock": ["multiplayer.relays"],
  "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team-1.0.0.tgz" }]
}
```

Install it with the right owner and mode:

```sh
sudo mkdir -p "/Library/Application Support/Muon"
sudo cp managed.json "/Library/Application Support/Muon/"
sudo chown root:wheel "/Library/Application Support/Muon/managed.json"
sudo chmod 644 "/Library/Application Support/Muon/managed.json"
```

- **`settings`** are defaults. They replace Muon's own, and each person can still change them in Settings, unless they're locked. The keys are the ones in `settings.json` (see [Settings](/docs/workspace/settings)). An unknown key or a wrong value is ignored and shown as a problem in Settings.
- **`lock`** lists settings people can't change. A locked setting always has the organization's value, or Muon's default when `settings` doesn't set one. Settings shows it with a lock and "Set by your organization", and edits to it in `settings.json` are ignored.
- **`extensions`** are installed at launch if they aren't yet. `source` is a path to a `.tgz` or a folder, or the id of a marketplace; leave it out to use the first marketplace that has the extension. People can disable these extensions but not uninstall them; Extensions shows "Installed by your organization".
- **No secrets.** Provider keys and tokens aren't settings, and managed settings never read or write `~/.muon/config.json`. Each person enters their own key.

Locking `multiplayer.enabled` off keeps shared projects off: Share and **Join a project…** aren't offered, and a join link says "Your organization turned shared projects off on this Mac."
