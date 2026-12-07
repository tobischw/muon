# Sharing presets, team profiles and managed settings

How Muon makes sharing quick to set up: presets for the share dialog, a team profile an organization installs, and a managed settings file for IT. The site's docs draw from this page. The share dialog itself is in `ux.md` §3, project policy in `protocol.md` §4.5.

## Sharing presets

**Share…** starts with a short list of ways to share, one line each. Picking one fills in the whole dialog: the role, how long the invite lasts, how many people can use it, and for a project shared for the first time, whose keys pay, what waits for approval and the daily budget. **Adjust** shows those fields, filled in, to change any of them. Everyone still waits for you to let them in.

Muon ships four in the bundled **Sharing presets** extension (`muon.sharing`), which you can turn off in Extensions:

| Preset | Role | Turns use | Invite | Waits for approval |
|---|---|---|---|---|
| Pair with someone | Collaborator | Their own keys | 1 day, 1 person | Commands |
| Small team | Collaborator | Their own keys | 7 days, up to 10 people | As in Settings |
| Review only | Commenter | | 7 days, up to 10 people | |
| Demo or class | Collaborator | This Mac's keys, $2 a day each | 1 hour, up to 30 people | Edits and commands |

Any extension can add presets with `contributes.sharingPresets`:

```json
"sharingPresets": [{
  "id": "pair", "title": "Pair with someone", "description": "One person, on their own keys. Commands wait for you.",
  "role": "collaborator", "turns": "members", "inviteExpires": "1d", "uses": 1, "floor": "autoEdit"
}]
```

| Field | Values | Default |
|---|---|---|
| `id`, `title`, `description` | the description is one line on who it's for | required |
| `role` | `viewer`, `commenter`, `collaborator`, `approver`, `admin` | required |
| `inviteExpires` | `1h`, `1d`, `7d`, `30d` | required |
| `uses` | 1 to 100 | 1 |
| `turns` | `members` (each person's keys) or `host` (this Mac's) | the team's, then `members` |
| `floor` | `autoEdit` (commands wait for approval) or `ask` (edits and commands do) | the team's, then `multiplayer.defaultFloor` |
| `dailyBudget` | US dollars a day per person, 0 to 1000; only with `"turns": "host"` | the team's, then `multiplayer.defaultDailyBudget` |

A preset can only hold what you could pick in the dialog by hand. `owner`, `fullAuto`, other expiries and a budget on members' own keys are problems, and the extension doesn't load. `turns`, `floor` and `dailyBudget` apply when a project is shared for the first time; a project already shared keeps its policy. The consent dialog lists presets as low risk: "Adds ways to share a project: who you invite, for how long, and on whose keys".

## Team profiles

An organization describes itself once, in an extension with `contributes.teams`:

```json
"teams": [{
  "id": "acme", "name": "Acme",
  "relays": ["wss://relay.acme.dev"],
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<base64url Ed25519 public key>" }],
  "presets": ["acme-default"],
  "policy": { "turns": "members", "floor": "autoEdit", "dailyBudget": 10 }
}]
```

What it does:
- **Relays** are added after the ones in `multiplayer.relays`. A Mac that shares registers with each, and its invites name them, so people on other networks reach it without setting anything up.
- **Servers** are hosts the organization runs, such as a build server, with the key each must present. Join lists them (see the team directory, built on `listTeams`).
- **Presets** name the extension's own `sharingPresets`. They're listed first in Share.
- **Policy** is the default for newly shared projects, field by field: what you pick in the dialog wins, then the team's value, then the setting. With several teams, each field comes from the first team that sets it.
- **Sign-in** (`sso`, optional): the company's identity provider, `{ "issuer", "clientId", "scopes"?, "params"?, "redirectPort"? }`. With it, the team's servers show **Sign in with Acme** instead of Ask to join, and the projects their rules cover open without waiting. The server side and examples for Okta, Google and Entra are in `sso.md`.

Checks: relays and server URLs are `wss://` (`ws://` only to localhost), host keys are 32 bytes of base64url without padding, `presets` must be the extension's own, `policy.floor` can't be `fullAuto`, and `sso.issuer` is `https://` (`http://` only to localhost), with `params` leaving alone what the sign-in sets itself. The consent dialog says plainly what a team does, under "Can change Muon", e.g. "Adds Acme's relay and servers, and sets defaults for sharing". Changing a relay, a server or its key, the presets or the policy asks again.

### For the rest of Muon

`Engine::teams() -> Vec<TeamInfo>` is the one place the engine reads teams from (Tauri `list_teams`, `api.listTeams()` in the UI). `TeamInfo` is:

```ts
interface TeamInfo {
  id: string;            // "<extensionId>/<teamId>", e.g. "acme.team/acme"
  extensionId: string;
  name: string;
  relays: string[];
  servers: { name: string; url: string; hostKey: string }[];
  presets: string[];     // SharingPreset ids, "<extensionId>/<presetId>"
  policy: { turns?: "members" | "host"; floor?: "ask" | "autoEdit"; dailyBudget?: number };
  sso?: { issuer: string; clientId: string; scopes: string[]; params: Record<string, string>; redirectPort?: number };
}
```

Only globally enabled extensions count. `Engine::sharing_relays()` is `multiplayer.relays` plus the teams' relays; `Engine::new_share_policy(chosen)` layers the dialog's choice, the team's policy and the settings.

## Making a team extension

An example is in `docs/examples/team-extension/`. To make your own:

1. **Pick an id** under your publisher, like `acme.team`, and fill in `muon-extension.json` as in the example.
2. **Run a relay** if people share from home networks: `muon-relay` on a host with a TLS certificate, as in `relay.md`. Put its `wss://` address in `relays`. A relay passes traffic along without being able to read it.
3. **Add your servers.** On each server that runs `muon-runner`, `muon-runner host-key` prints its `hostKey`: the server's Ed25519 public key in base64url (and its fingerprint, to compare). Its `url` is the address people connect to, such as `wss://muon.acme.dev/chamber` behind your TLS proxy. Muon checks the key on every connection, so a wrong one fails safely.
4. **Add presets** for how your teams usually share, and list their ids in `presets`.
5. **Set the policy** you want new shares to start with.

Then distribute it in one of three ways:
- **A marketplace.** Publish it to your organization's marketplace (`docs/marketplace-protocol.md`); people install it from Extensions.
- **A file.** Pack it (`node tools/mock-marketplace/pack.mjs <folder>`) and hand out the `.tgz`; people install it with Extensions → Install from file.
- **The managed file**, below, which installs it on every Mac for you.

## Managed settings

For IT: an optional file, owned by root, that sets settings, locks some of them and installs extensions.

- **Where:** `/Library/Application Support/Muon/managed.json` on a Mac (`/etc/muon/managed.json` on Linux).
- **Who may write it:** Muon reads it only if root owns it and neither its group nor others can write it (for example `sudo chown root:wheel managed.json && sudo chmod 644 managed.json`). Otherwise it's ignored, and Settings shows why. Muon checks the open file's owner and mode, so it can't be swapped between the check and the read.
- **When:** once, at launch. Changes apply the next time Muon starts.

```json
{
  "settings": { "multiplayer.enabled": true, "multiplayer.relays": ["wss://relay.acme.dev"] },
  "lock": ["multiplayer.relays"],
  "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team-1.0.0.tgz" }]
}
```

- **`settings`** are checked against Muon's settings like `settings.json` is; an unknown key or a wrong value is ignored and shown as a problem in Settings. A value replaces Muon's default, and a person's own `settings.json` still wins for settings that aren't locked.
- **`lock`** lists settings people can't change. A locked setting always takes the organization's value (or Muon's default, when `settings` doesn't set one). Settings shows it with a lock and "Set by your organization", its control is disabled, and changing it is refused, also from the JSON editor, where the entry is ignored with a problem.
- **`extensions`** install at launch when they aren't installed yet. `source` is a path to a packaged extension (`.tgz`) or a folder, the id of a marketplace in `extensions.marketplaces` (which `settings` can set), or left out for the first enabled marketplace that has it. They're installed with what they declare granted, since the organization chose them. People can disable them but not uninstall them while they're listed; Extensions shows "Installed by your organization".
- **No secrets.** Only settings in the registry can be set, and keys and tokens are never settings: they live in `~/.muon/config.json`, which managed settings never read or write. A provider key has to be entered by each person, or come from a command the organization sets: `auth.command` (Anthropic) and `auth.commands` (the others) can be set and locked here, and the key the command prints stays in memory (providers.md, "Keys from a command").

For testing, debug builds read the path in `MUON_MANAGED_FILE` instead, which may also be owned by the current user. Release builds ignore the variable, so nothing that can set Muon's environment can install extensions without asking.
