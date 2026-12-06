# Teams and managed settings

An organization sets Muon up once for everyone with two things: a **team extension** that names its relays, servers and ways to share, and a **managed settings** file IT puts on each Mac. [A company](/docs/multiplayer/company) walks through both.

## Team extensions

A team extension has `teams` in its `contributes`, often with `sharingPresets` beside it. [docs/examples/team-extension](https://github.com/tobischw/muon/tree/main/docs/examples/team-extension) is a complete one.

```json
"teams": [{
  "id": "acme", "name": "Acme",
  "relays": ["wss://relay.acme.dev"],
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<muon-runner host-key>" }],
  "presets": ["acme-default"],
  "policy": { "turns": "members", "floor": "autoEdit", "dailyBudget": 10 }
}]
```

| Field | What it does |
|---|---|
| `relays` | Macs that share register with them, and invites name them. |
| `servers` | Runners the organization runs, each with the key it must present. **Join a project…** lists them. |
| `presets` | The extension's own `sharingPresets`, listed first in the Share dialog. |
| `policy` | Defaults for newly shared projects. The dialog's choice wins, then the team's, then Settings. |
| `sso` | Company sign-in. See [Company sign-in](/docs/multiplayer/sso). |

A preset has an `id`, a `title`, a one-line `description` and these fields; `policy` takes the last three:

| Field | Values |
|---|---|
| `role` | `viewer`, `commenter`, `collaborator`, `approver` or `admin` |
| `inviteExpires` | `1h`, `1d`, `7d` or `30d` |
| `uses` | 1 to 100 (default 1) |
| `turns` | `members` (each person's own keys) or `host` (the sharing Mac's) |
| `floor` | `autoEdit` (commands wait for approval) or `ask` (edits and commands do) |
| `dailyBudget` | US dollars a day per person, only with `"turns": "host"` |

Nothing can go past what the Share dialog offers, and addresses must be `wss://`; an extension that breaks these rules doesn't load. Installing one, or an update that changes these fields, asks first and says what it does: "Adds Acme's relay and servers, and sets defaults for sharing". Hand it out through your marketplace, as a `.tgz` for **Extensions → Install from file…** ([Building an extension](/docs/extensions/building)), or with managed settings.

## Your team's servers in Join

**Join a project…** lists each team server. Until this Mac is a member, the row offers **Ask to join**, and whoever runs the server lets them in; `muon-runner team-invite` makes one link that does the same. Then the row lists the server's projects, each with **Join**, which waits for an admin and starts as Viewer. With company sign-in, the **Team** view takes its place.

A server lists projects shared with `muon-runner serve --share <project> --listed`, or every project under the Team server profile, only to its members, and only their names and descriptions.

## Managed settings

An optional file that sets settings, locks some, and installs extensions.

| | |
|---|---|
| Where | `/Library/Application Support/Muon/managed.json` (`/etc/muon/managed.json` on Linux) |
| Owner | root, and writable by nobody else. Otherwise Muon ignores it, and Settings says why. |
| When | Read once, at launch |

```json
{
  "settings": { "multiplayer.enabled": true, "multiplayer.relays": ["wss://relay.acme.dev"] },
  "lock": ["multiplayer.relays"],
  "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team-1.0.0.tgz" }]
}
```

- **`settings`** replace Muon's defaults, with the keys of [`settings.json`](/docs/workspace/settings). People can change them unless they're locked. Unknown keys and wrong values are ignored, and shown as problems in Settings.
- **`lock`** lists settings people can't change, marked "Set by your organization". Locking `multiplayer.enabled` off hides Share and **Join a project…**.
- **`extensions`** are installed at launch. `source` is a `.tgz`, a folder, or a marketplace id; without it, the first marketplace that has the extension. People can disable them but not uninstall them.
- **No secrets.** Managed settings never touch keys or tokens.
