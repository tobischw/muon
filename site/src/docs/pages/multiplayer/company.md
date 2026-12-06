# A company

IT sets Muon up once. Then people sign in with their company account and open projects from a list, without invites or codes. Skip to the part [for employees](#for-employees) if IT has done its part.

## For IT

### 1. Run a team server

On a server that stays on, [install `muon-runner`](/docs/remote/runners#set-one-up) and set it up with the Team server profile and the address people will use:

```sh
muon-runner up --profile muon.runners/team --addr wss://muon.acme.dev/chamber
muon-runner host-key    # the key for the team extension
```

Serve that address over TLS from a proxy, such as Caddy [as for a relay](/docs/multiplayer/relays#option-a-behind-caddy). Projects are the git repositories in the runner's projects folder.

### 2. Register an app at your provider

Use the redirect URI `http://127.0.0.1/callback`.

| Provider | Register | `issuer` | Rules match |
|---|---|---|---|
| Okta | An OIDC **Native Application** with the Authorization Code and Refresh Token grants. Add a groups claim to ID tokens. | `https://acme.okta.com` | Group names |
| Google Workspace | An OAuth client of type **Desktop app**, consent screen Internal. Keep its secret. | `https://accounts.google.com` | `domain` or `email`, since Google sends no groups |
| Microsoft Entra ID | A single-tenant app on the **Mobile and desktop applications** platform, with public client flows on. Add the groups claim. | `https://login.microsoftonline.com/<tenant id>/v2.0` | Group object ids |

### 3. Set the server's rules

In `~/.muon-runner/settings.json` on the server:

```json
{
  "multiplayer.sso": {
    "issuer": "https://acme.okta.com",
    "clientId": "0oa8f2kq1xYbZ9w3h5d7",
    "groups": ["eng", "eng-leads"],
    "rules": [
      { "group": "eng", "projects": ["*"], "role": "collaborator" },
      { "group": "eng-leads", "projects": ["*"], "role": "approver" }
    ]
  }
}
```

`groups` are who may sign in at all, and `rules` which projects they open without asking, as what. Google also needs `"domains": ["acme.com"]`. Save the client secret if there is one, check, and restart the runner:

```sh
muon-runner sso set-secret < secret.txt
muon-runner sso test    # checks the provider, and says who each rule lets in
```

Every field is in [Company sign-in](/docs/multiplayer/sso).

### 4. Make a team extension

Start from [the example](https://github.com/tobischw/muon/tree/main/docs/examples/team-extension), give it an id like `acme.team`, and name the server and the provider:

```json
"teams": [{
  "id": "acme", "name": "Acme",
  "sso": { "issuer": "https://acme.okta.com", "clientId": "0oa8f2kq1xYbZ9w3h5d7", "scopes": ["groups"] },
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<host-key>" }]
}]
```

For Google, replace `scopes` with `"params": { "hd": "acme.com", "access_type": "offline" }`; for Entra, leave `scopes` out. Relays, presets and sharing defaults can go here too ([Teams and managed settings](/docs/multiplayer/teams)). Pack it with `node tools/mock-marketplace/pack.mjs acme.team`.

### 5. Push managed settings

Put the packed extension and this `managed.json` on every Mac, owned by root:

```json
{
  "settings": { "multiplayer.enabled": true },
  "lock": ["multiplayer.enabled"],
  "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team-1.0.0.tgz" }]
}
```

```sh
sudo mkdir -p "/Library/Application Support/Muon"
sudo cp managed.json acme.team-1.0.0.tgz "/Library/Application Support/Muon/"
sudo chown root:wheel "/Library/Application Support/Muon/managed.json"
sudo chmod 644 "/Library/Application Support/Muon/managed.json"
```

Muon reads it at launch and installs the extension ([Managed settings](/docs/multiplayer/teams#managed-settings)).

## For employees

1. Open Muon and click **Sign in with Acme** on the start page.
2. Sign in on the page your browser opens. If you're already signed in there, it comes straight back.
3. Open the **Team** view in the activity bar. It lists your projects, then the ones you can open, in muted text.
4. Click **Open** to join one. **Ask to join** waits for an admin.
5. If Muon asks, add a provider key: your turns use your own keys unless the project pays.

## What you'll see

- The project as a tab labeled with its computer, like `Acme build server`.
- Who you're signed in as, with **Sign out**, in **Settings → Multiplayer**.
- **Sign in again** after a week, usually one click.
- If you leave the company, the server's projects leave Muon within the hour.
