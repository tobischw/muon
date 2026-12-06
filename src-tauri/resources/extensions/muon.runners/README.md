# Runner profiles

Defaults for setting up `muon-runner` on a machine that stays on. `muon-runner up` asks which one to use, or takes `--profile`:

| Profile | Projects | Turns use | Terminals |
|---|---|---|---|
| Personal server (`muon.runners/personal`) | `~/projects` | The server's keys | Only you |
| Team server (`muon.runners/team`) | `~/projects`, listed for the server's members | Each person's own keys; invites start from the Small team preset | Only you |
| CI box (`muon.runners/ci-box`) | `~/projects` | The server's keys, $20 a day per person | You and admins; pick it only for a container or VM used for nothing else |

A profile is only applied on a runner whose owner picks it. Muon shows which profile each runner uses in Settings → Computers.

## Add your own

Any extension can contribute `runnerProfiles`:

```json
"runnerProfiles": [{
  "id": "build", "title": "Build server", "description": "Shared builds, on the server's keys.",
  "projects": "/srv/projects", "turns": "host", "dailyBudget": 10,
  "providers": ["anthropic"], "relays": ["wss://relay.example.org"], "sharingPreset": "muon.sharing/small-team"
}]
```

| Field | Values | Default |
|---|---|---|
| `id`, `title`, `description` | | required |
| `projects` | a full path or one starting with `~/` | asked |
| `turns` | `host` (the runner's keys) or `members` (each person's) | `host` |
| `dailyBudget` | US dollars a day per person, 0 to 1000; only with `host` | none |
| `sandbox` | `true` when the runner is a container or VM used for nothing else | `false` |
| `listed` | `true` to list its projects for the runner's members, who may ask to join them | `false` |
| `providers` | provider ids whose keys `up` asks for | none |
| `relays` | `wss://` relay addresses, after the runner's own | none |
| `sharingPreset` | one of the extension's `sharingPresets`, or `<extensionId>/<presetId>` | none |
