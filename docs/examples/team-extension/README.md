# Acme (example team extension)

An example of what an organization ships so its people can share projects without setting anything up: its relay, its build server, a preset for how Acme shares, and defaults for new shares. Copy this folder and change the values; `docs/multiplayer/teams.md` has the details.

What it does once installed:
- **Relay.** Every Mac that shares a project registers with `wss://relay.acme.dev`, and its invites name it, besides any relays the person set up.
- **Server.** "Acme build server" is listed in Join, and Muon only accepts it if it presents the key in `hostKey`.
- **Preset.** "Acme colleagues" is first in Share: collaborators on their own keys, up to 20 people for 30 days, commands waiting for approval.
- **Defaults.** A newly shared project starts with turns on each person's own keys, commands waiting for approval, and a $10 daily budget if someone switches to this Mac's keys.

The consent dialog says: "Adds Acme's relay and server, and sets defaults for sharing".

## Make it yours

1. Change `id` to your publisher (`yourorg.team`), and `displayName`, `description` and `publisher`.
2. Run a relay (`muon-relay`, see `docs/multiplayer/relay.md`) and put its `wss://` address in `relays`.
3. For each server, run `muon-runner host-key` on it and put the output in `hostKey`, with the address people connect to in `url`.
4. Adjust the preset and the `policy`.
5. To let people in with their company account instead of invites, add an `sso` block with your identity provider's issuer and client id; `docs/multiplayer/sso.md` has the fields for Okta, Google and Entra.

## Hand it out

- **Marketplace:** publish it to your organization's marketplace.
- **File:** `node tools/mock-marketplace/pack.mjs <this folder> --out dist` packs it; people use Extensions → Install from file….
- **Managed settings:** list it in `/Library/Application Support/Muon/managed.json` and every Mac installs it at launch:

```json
{ "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team-1.0.0.tgz" }] }
```
